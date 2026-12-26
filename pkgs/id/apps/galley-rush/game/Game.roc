import lib.RocJson
import lib.RocText

# Galley Rush: two cooks share one oven and must coordinate each ticket.
#
# Each round has one ticket and one oven slot. Cook A and Cook B each lock a
# dish choice. The first lock only records a claim; the second resolves the
# round once, so two claims can never enqueue two bakes. Matching the ticket
# earns a point. A mismatch burns the single slot. All choices are explicit
# inputs and the order sequence is a pure function of the saved seed.

Model : {
    seed : U64,
    round : U64,
    score : U64,
    burnt : U64,
    baked : U64,
    claim_a : U64,
    claim_b : U64,
    active : U64,
    done : Bool,
    points : U64,
    streak : U64,
    best_streak : U64,
    notice : Str,
    solo : Bool,
}

Game := {}. {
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

claim_none : U64
claim_none = 9

round_limit : U64
round_limit = 8

seed_limit : U64
seed_limit = 999999

init : U64 -> Model
init = |seed| {
    seed: seed % 1000000,
    round: 1,
    score: 0,
    burnt: 0,
    baked: 0,
    claim_a: claim_none,
    claim_b: claim_none,
    active: 0,
    done: Bool.False,
    points: 0,
    streak: 0,
    best_streak: 0,
    notice: "",
    solo: Bool.False,
}

## No clock subscription: every key, touch or line command is one manual step.
update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    event = canonical(raw)
    if event == "" {
        # Empty line / keepalive: never drops a pending claim or a paid hint.
        model
    } else if event == "reset" or event == "r" {
        { ..init(model.seed), solo: model.solo }
    } else if model.done and (event == "next" or event == "n") {
        { ..init(model.seed + 1), solo: model.solo }
    } else if model.done {
        # Pointer presses/drags stay silent; typed play gets directions.
        if Str.starts_with(event, "{") { model }
        else { { ..model, notice: "Service complete — [Next] new shift or [Reset] replay this seed." } }
    } else if event == "next" or event == "n" {
        { ..model, notice: "Next shift unlocks after ticket ${round_limit.to_str()} — finish this service first." }
    } else if event == "solo" or event == "duo" {
        # Cook mode is setup, not a mid-shift dodge: solo's CPU is reliable
        # early but foolable in rush rounds, so switching after ticket one
        # would let a player take both halves of the bargain.
        if model.baked > 0 or model.claim_a != claim_none or model.claim_b != claim_none {
            { ..model, notice: "Cook mode locks once service starts — [Reset] to change it." }
        } else if event == "duo" {
            { ..model, solo: Bool.False, notice: "Two cooks: both lock a dish." }
        } else {
            { ..model, solo: !model.solo, notice: if model.solo { "Two cooks: both lock a dish." } else { "Solo: the CPU cook locks with you (rush clues can fool it)." } }
        }
    } else if event == "hint" or event == "h" {
        if Str.contains(model.notice, "Hint:") { model }
        else if model.points < 25 { { ..model, notice: "Hint costs 25 pts — you have ${model.points.to_str()}. Match a ticket first." } }
        else { { ..model, points: model.points - 25, notice: "Hint: ${ticket_clue(ticket(model))} means ${recipe_name(ticket(model))}. (-25 pts)" } }
    } else if event == "tab" or event == "swap" or event == "p" {
        # A cook who has locked a dish is done until the round settles.
        if model.claim_a == claim_none and model.claim_b == claim_none {
            { ..model, active: 1 - model.active }
        } else {
            { ..model, notice: "A cook already locked — the other cook must choose Soup, Stew or Tart." }
        }
    } else {
        command = named_claim(event)
        if command.valid {
            record_claim(model, command.cook, command.recipe)
        } else {
            recipe = parse_recipe(event)
            if recipe <= 2 {
                record_claim(model, model.active, recipe)
            } else {
                pointer_recipe = click_recipe(event)
                if pointer_recipe <= 2 {
                    record_claim(model, model.active, pointer_recipe)
                } else if Str.starts_with(event, "{") {
                    model
                } else {
                    { ..model, notice: "Choose Soup, Stew or Tart (0/1/2), Tab swaps cook, Hint helps." }
                }
            }
        }
    }
}

## The CPU cook reads the ticket name in early rounds and the clue in
## rush rounds, where one seed in three fools it into the next dish.
cpu_recipe : Model -> U64
cpu_recipe = |model|
    if model.round < 5 { ticket(model) }
    else if (model.seed + model.round) % 3 == 0 { (ticket(model) + 1) % 3 }
    else { ticket(model) }

record_claim : Model, U64, U64 -> Model
record_claim = |model, cook, recipe| {
    if recipe > 2 {
        model
    } else if cook == 0 and model.claim_a == claim_none {
        after_a = { ..model, claim_a: recipe, active: 1 }
        if model.solo { settle({ ..after_a, claim_b: cpu_recipe(model) }) } else { settle(after_a) }
    } else if cook == 1 and model.claim_b == claim_none {
        after_b = { ..model, claim_b: recipe, active: 0 }
        if model.solo { settle({ ..after_b, claim_a: cpu_recipe(model) }) } else { settle(after_b) }
    } else if cook == 0 {
        { ..model, notice: "Cook A already locked — Cook B, choose Soup, Stew or Tart." }
    } else {
        { ..model, notice: "Cook B already locked — Cook A, choose Soup, Stew or Tart." }
    }
}

settle : Model -> Model
settle = |model| {
    if model.claim_a == claim_none or model.claim_b == claim_none {
        model
    } else {
        won = model.claim_a == ticket(model) and model.claim_b == ticket(model)
        finished = model.round >= round_limit
        gained = if won { 1 } else { 0 }
        burned = if won { 0 } else { 1 }
        streak = if won { model.streak + 1 } else { 0 }
        earned = if won { 100 + 25 * model.streak } else { 0 }
        {
            ..model,
            round: if finished { model.round } else { model.round + 1 },
            score: model.score + gained,
            burnt: model.burnt + burned,
            baked: model.baked + 1,
            claim_a: claim_none,
            claim_b: claim_none,
            active: 0,
            done: finished,
            points: model.points + earned,
            streak,
            best_streak: if streak > model.best_streak { streak } else { model.best_streak },
            notice: if won { "Matched ${recipe_name(ticket(model))}! +${earned.to_str()} pts${if streak >= 2 { "  COMBO x${streak.to_str()}" } else { "" }}" } else { "Burned — ticket was ${recipe_name(ticket(model))}. Streak lost." },
        }
    }
}

## Ticket values: 0 soup, 1 stew, 2 tart. Rotating from the saved seed
## keeps every replay deterministic without host entropy or a clock.
ticket : Model -> U64
ticket = |model| (model.seed + model.round - 1) % 3

## Buttons are typed verbatim by hosts, so "[Soup]", "SOUP" and "soup"
## must all mean the same dish; likewise [Reset]/[Swap]/[Hint]/[Solo].
## Canonical form is trimmed, lowercased and bracket-free. Pointer JSON
## keys/values are already lowercase, so it passes through unharmed.
canonical : Str -> Str
canonical = |raw| RocText.text_of(List.keep_if(List.map(Str.to_utf8(RocText.trim(raw)), |byte| if byte >= 65 and byte <= 90 { byte + 32 } else { byte }), |byte| byte != 91 and byte != 93))

parse_recipe : Str -> U64
parse_recipe = |event|
    if event == "0" or event == "soup" or event == "Soup" {
        0
    } else if event == "1" or event == "stew" or event == "Stew" {
        1
    } else if event == "2" or event == "tart" or event == "Tart" {
        2
    } else {
        claim_none
    }

named_claim : Str -> { valid : Bool, cook : U64, recipe : U64 }
named_claim = |event| {
    if event == "a 0" or event == "a0" or event == "a soup" or event == "A soup" {
        { valid: Bool.True, cook: 0, recipe: 0 }
    } else if event == "a 1" or event == "a1" or event == "a stew" or event == "A stew" {
        { valid: Bool.True, cook: 0, recipe: 1 }
    } else if event == "a 2" or event == "a2" or event == "a tart" or event == "A tart" {
        { valid: Bool.True, cook: 0, recipe: 2 }
    } else if event == "b 0" or event == "b0" or event == "b soup" or event == "B soup" {
        { valid: Bool.True, cook: 1, recipe: 0 }
    } else if event == "b 1" or event == "b1" or event == "b stew" or event == "B stew" {
        { valid: Bool.True, cook: 1, recipe: 1 }
    } else if event == "b 2" or event == "b2" or event == "b tart" or event == "B tart" {
        { valid: Bool.True, cook: 1, recipe: 2 }
    } else {
        { valid: Bool.False, cook: 0, recipe: claim_none }
    }
}

## Primary touch release on the three recipe cells (x=0..2, y=2).
## A press, drag, secondary click or off-row tap is not a game step.
click_recipe : Str -> U64
click_recipe = |event| match RocJson.decode(event) {
    Ok(doc) => {
        is_release = RocJson.get_string_or(doc, "type", "") == "pointer" and RocJson.get_string_or(doc, "event", "") == "release"
        is_click = is_release and RocJson.get_string_or(doc, "button", "") == "primary" and RocJson.get_bool_or(doc, "is_click", Bool.False)
        x = u64_field(doc, "x")
        y = u64_field(doc, "y")
        if is_click and y == 2 and x <= 2 { x } else { claim_none }
    }
    Err(_) => claim_none
}

goal_line : Model -> Str
goal_line = |model| {
    left = round_limit - model.baked
    if model.score + left < 6 { "Goal: match 6/${round_limit.to_str()} — DANGER: out of reach, play for points." }
    else if model.score + left == 6 { "Goal: match 6/${round_limit.to_str()} — DANGER: every remaining ticket must match." }
    else { "Goal: match 6/${round_limit.to_str()} tickets to save the service." }
}


## Declared buttons are state-aware and every label works verbatim:
## no [Swap]/[Solo] once a cook has locked or service has started, and
## the mode button names the mode it switches to ([Solo] vs [Duo]).
buttons_line : Model -> Str
buttons_line = |model|
    if model.done {
        "Buttons: [Next] [Reset]"
    } else if model.claim_a != claim_none or model.claim_b != claim_none or model.baked > 0 {
        if model.claim_a == claim_none and model.claim_b == claim_none {
            "Buttons: [Soup] [Stew] [Tart] [Swap] [Hint] [Reset]"
        } else {
            "Buttons: [Soup] [Stew] [Tart] [Hint] [Reset]"
        }
    } else if model.solo {
        "Buttons: [Soup] [Stew] [Tart] [Swap] [Hint] [Duo] [Reset]"
    } else {
        "Buttons: [Soup] [Stew] [Tart] [Swap] [Hint] [Solo] [Reset]"
    }

view : Model -> Str
view = |model| {
    if model.done {
        "${if model.score >= 6 { "YOU WIN" } else { "YOU LOSE" }} — GALLEY RUSH service complete\nBaked: ${model.baked.to_str()}  matched tickets: ${model.score.to_str()}  burned: ${model.burnt.to_str()}  points: ${model.points.to_str()}  best streak: ${model.best_streak.to_str()}  grade: ${grade(model)}\n${result_summary(model)}\n${buttons_line(model)}  ([Next] new shift, [Reset] replay this seed)"
    } else {
        ticket_name = if model.round >= 5 { "clue: ${ticket_clue(ticket(model))} (rush round — name it from the clue)" } else { recipe_name(ticket(model)) }
        a_status = if model.claim_a == claim_none { "ready" } else { "locked" }
        b_status = if model.claim_b == claim_none { "ready" } else { "locked" }
        active_name = if model.active == 0 { "Cook A" } else { "Cook B" }
        mode = if model.solo { "Solo (CPU cook)" } else { "Two cooks" }
        "GALLEY RUSH — Round ${model.round.to_str()}/${round_limit.to_str()}\nTicket: ${ticket_name}  |  oven: one dish per round\n[0] Soup    [1] Stew    [2] Tart    [Tab] swap cook    [R] reset    Hint: 25 pts\n${buttons_line(model)}\nCook A: ${a_status}    Cook B: ${b_status}    Mode: ${mode}\n${active_name}, choose 0/1/2 (Tab swaps cooks)\nMatched: ${model.score.to_str()}  Burned: ${model.burnt.to_str()}  Points: ${model.points.to_str()}  Streak: ${model.streak.to_str()}\n${goal_line(model)}\n${model.notice}"
    }
}

layout : Model, U64, U64 -> Str
layout = |model, width, _height|
    if width < 48 { compact_view(model) } else { view(model) }

## Keep the ticket and all three touch targets on short, stable rows on
## phone-sized layouts. Touch clicks at y=2 always name one recipe.
compact_view : Model -> Str
compact_view = |model|
    if model.done {
        "${if model.score >= 6 { "YOU WIN" } else { "YOU LOSE" }} — Galley Rush complete\nMatched ${model.score.to_str()}  Burned ${model.burnt.to_str()}  Points ${model.points.to_str()}  grade: ${grade(model)}\n${result_summary(model)}\n${buttons_line(model)}"
    } else {
        # Same rush clue, goal/danger and notice as the full view: a narrow
        # layout must not leak the dish name or hide why input was refused.
        # The recipe row stays on line 3 (y=2) for touch clicks.
        ticket_name = if model.round >= 5 { "clue: ${ticket_clue(ticket(model))} (rush round)" } else { recipe_name(ticket(model)) }
        a_status = if model.claim_a == claim_none { "ready" } else { "locked" }
        b_status = if model.claim_b == claim_none { "ready" } else { "locked" }
        active_name = if model.active == 0 { "Cook A" } else { "Cook B" }
        mode = if model.solo { "Solo" } else { "Two cooks" }
        "Galley Rush ${model.round.to_str()}/${round_limit.to_str()}\nTicket: ${ticket_name}\n0 Soup  1 Stew  2 Tart\nA ${a_status}  B ${b_status}  ${mode}\n${active_name}: choose 0/1/2\nMatched ${model.score.to_str()}  Burned ${model.burnt.to_str()}  Points ${model.points.to_str()}  Streak ${model.streak.to_str()}\n${goal_line(model)}\n${model.notice}\n${buttons_line(model)}"
    }

wants : Model -> Str
wants = |_model| "{}"

result_outcome : Model -> Str
result_outcome = |model|
    if !model.done {
        "in_progress"
    } else if model.score >= 6 {
        "service_saved"
    } else {
        "service_failed"
    }

result_summary : Model -> Str
result_summary = |model|
    if model.score >= 6 {
        "Service saved: ${model.score.to_str()} tickets matched."
    } else {
        "Service missed: ${model.score.to_str()} of ${round_limit.to_str()} tickets matched."
    }

records : Model -> Str
records = |model| encode_or_crash(
    RocJson.Object([
        { key: "round", value: RocJson.Number(model.round.to_str()) },
        { key: "score", value: RocJson.Number(model.score.to_str()) },
        { key: "burnt", value: RocJson.Number(model.burnt.to_str()) },
        { key: "points", value: RocJson.Number(model.points.to_str()) },
        { key: "best_streak", value: RocJson.Number(model.best_streak.to_str()) },
        { key: "baked", value: RocJson.Number(model.baked.to_str()) },
        { key: "active_cook", value: RocJson.String(if model.active == 0 { "A" } else { "B" }) },
        { key: "ticket", value: RocJson.String(recipe_name(ticket(model))) },
        { key: "done", value: RocJson.Bool(model.done) },
        {
            key: "app_result",
            value: RocJson.Object([
                { key: "app_id", value: RocJson.String("galley-rush") },
                { key: "result_kind", value: RocJson.String("match") },
                { key: "players", value: RocJson.Array([RocJson.String("Cook A"), RocJson.String("Cook B")]) },
                { key: "outcome", value: RocJson.String(result_outcome(model)) },
                { key: "summary", value: RocJson.String(result_summary(model)) },
            ]),
        },
    ]),
)

## Versioned and bounded portable save. The game stores only small counters,
## two pending choices and a clamped seed; invalid or oversized saves reset.
snapshot : Model -> Str
snapshot = |model| encode_or_crash(
    RocJson.Object([
        { key: "version", value: RocJson.Number("3") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "round", value: RocJson.Number(model.round.to_str()) },
        { key: "score", value: RocJson.Number(model.score.to_str()) },
        { key: "burnt", value: RocJson.Number(model.burnt.to_str()) },
        { key: "baked", value: RocJson.Number(model.baked.to_str()) },
        { key: "claim_a", value: RocJson.Number(model.claim_a.to_str()) },
        { key: "claim_b", value: RocJson.Number(model.claim_b.to_str()) },
        { key: "active", value: RocJson.Number(model.active.to_str()) },
        { key: "points", value: RocJson.Number(model.points.to_str()) },
        { key: "streak", value: RocJson.Number(model.streak.to_str()) },
        { key: "best_streak", value: RocJson.Number(model.best_streak.to_str()) },
        { key: "solo", value: RocJson.Number(if model.solo { "1" } else { "0" }) },
    ]),
)

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Ok(doc) => {
        version = u64_field(doc, "version")
        seed = u64_field(doc, "seed")
        round = u64_field(doc, "round")
        score = u64_field(doc, "score")
        burnt = u64_field(doc, "burnt")
        baked = u64_field(doc, "baked")
        claim_a = u64_field(doc, "claim_a")
        claim_b = u64_field(doc, "claim_b")
        active = u64_field(doc, "active")
        points = if version >= 2 { u64_field(doc, "points") } else { 0 }
        streak = if version >= 2 { u64_field(doc, "streak") } else { 0 }
        best_streak = if version >= 2 { u64_field(doc, "best_streak") } else { 0 }
        solo = version == 3 and u64_field(doc, "solo") == 1
        done = baked == round_limit
        valid = Str.count_utf8_bytes(text) <= 384
            and (version == 1 or version == 2 or version == 3)
            and (version != 3 or u64_field(doc, "solo") <= 1)
            and points <= (if score == 0 { 0 } else { 100 * score + 25 * score * (score - 1) / 2 })
            and streak <= score and best_streak <= score and best_streak >= streak
            and (!solo or (claim_a == claim_none and claim_b == claim_none))
            and seed <= seed_limit
            and round >= 1 and round <= round_limit
            and score <= round_limit and burnt <= round_limit
            and baked == score + burnt
            and (if done { score + burnt == round_limit } else { score + burnt == round - 1 })
            and (claim_a == claim_none or claim_a <= 2)
            and (claim_b == claim_none or claim_b <= 2)
            and !(claim_a != claim_none and claim_b != claim_none)
            and active <= 1
            and (claim_a == claim_none or active == 1)
            and (claim_b == claim_none or active == 0)
            and (!done or (claim_a == claim_none and claim_b == claim_none))
        if !valid {
            init(0)
        } else {
            { seed, round, score, burnt, baked, claim_a, claim_b, active, done, points, streak, best_streak, notice: "", solo }
        }
    }
    Err(_) => init(0)
}

ticket_clue : U64 -> Str
ticket_clue = |recipe|
    if recipe == 0 { "brothy" } else if recipe == 1 { "hearty" } else { "sweet" }

grade : Model -> Str
grade = |model|
    if model.points >= 900 { "S" } else if model.points >= 700 { "A" } else if model.points >= 500 { "B" } else { "C" }

recipe_name : U64 -> Str
recipe_name = |recipe|
    if recipe == 0 { "Soup" } else if recipe == 1 { "Stew" } else { "Tart" }

field = |value, key| match RocJson.get(value, key) {
    Ok(found) => found
    Err(_) => RocJson.Null
}

u64_field : RocJson, Str -> U64
u64_field = |value, key| match RocJson.as_number(field(value, key)) {
    Ok(text) => match U64.from_str(text) {
        Ok(number) => number
        Err(_) => claim_none
    }
    Err(_) => claim_none
}

encode_or_crash = |value| match RocJson.encode(value) {
    Ok(text) => text
    Err(_) => crash "galley-rush attempted to encode invalid JSON"
}

# --- executable oracles ----------------------------------------------------

play : U64, List(Str) -> Model
play = |seed, actions| List.fold(actions, init(seed), |model, action| update(model, 0, action))

expect init(0).round == 1 and ticket(init(0)) == 0 and init(0).baked == 0
expect Str.contains(view(init(0)), "Cook A") and Str.contains(view(init(0)), "[2] Tart")
expect Str.contains(layout(init(0), 40, 16), "0 Soup  1 Stew  2 Tart")

# Hotseat can change cook before the first lock. The second cook then owns
# the next manual step rather than inheriting the first cook's pending claim.
expect {
    cook_b = update(init(0), 1, "tab")
    after_b = update(cook_b, 2, "soup")
    cook_b.active == 1 and after_b.claim_a == claim_none
        and after_b.claim_b == 0 and after_b.baked == 0
}

# Oracle: the model's one-oven invariant is baked == score + burnt. Cook A's
# claim is only queued; Cook B's matching claim resolves exactly one dish.
expect {
    one_claim = update(init(0), 1, "a soup")
    settled = update(one_claim, 2, "b soup")
    one_claim.baked == 0
        and one_claim.round == 1
        and settled.baked == 1
        and settled.round == 2
        and settled.score == 1
        and settled.burnt == 0
        and settled.score + settled.burnt == settled.baked
}

# A disagreement settles one shared oven slot. A single next-round claim is
# recorded, but it cannot produce another bake before the other cook locks.
expect {
    mismatch = update(update(init(0), 1, "a soup"), 2, "b tart")
    next_claim = update(mismatch, 2, "b soup")
    mismatch.baked == 1 and mismatch.burnt == 1
        and next_claim.round == mismatch.round
        and next_claim.baked == mismatch.baked
        and next_claim.burnt == mismatch.burnt
        and next_claim.baked == next_claim.score + next_claim.burnt
        and next_claim.claim_a == claim_none
        and next_claim.claim_b == 0
}

# The same explicit action stream and seed replay to byte-identical records.
expect {
    actions = ["a soup", "b soup", "a stew", "b stew", "a tart", "b tart"]
    first = play(11, actions)
    again = play(11, actions)
    first == again and records(first) == records(again)
}

# Touch only commits on a primary click release on the recipe row.
touch_release = |x, y| "{\"button\":\"primary\",\"event\":\"release\",\"is_click\":true,\"type\":\"pointer\",\"x\":${x},\"y\":${y}}"
touch_press = "{\"type\":\"pointer\",\"event\":\"press\",\"x\":0,\"y\":2}"
expect update(init(0), 1, touch_release("0", "2")) == update(init(0), 1, "soup")
expect update(init(0), 1, touch_press) == init(0)
expect update(init(0), 1, touch_release("3", "2")) == init(0)

# Versioned saves preserve a pending cook and reject malformed / future saves.
expect restore(snapshot(update(init(7), 0, "1"))) == update(init(7), 0, "1")
expect restore("{\"version\":3}") == init(0)
expect restore("not a save") == init(0)

# Completing eight tickets returns a durable result record.
expect {
    finished = play(0, [
        "a soup", "b soup", "a stew", "b stew", "a tart", "b tart",
        "a soup", "b soup", "a stew", "b stew", "a tart", "b tart",
        "a soup", "b soup", "a stew", "b stew",
    ])
    finished.done and finished.baked == round_limit
        and Str.contains(records(finished), "\"app_id\":\"galley-rush\"")
        and Str.contains(records(finished), "\"result_kind\":\"match\"")
}

# Combo scoring + clue rounds + full-shift completion (lane RG oracle).
expect {
    perfect = play(0, [
        "a soup", "b soup", "a stew", "b stew", "a tart", "b tart",
        "a soup", "b soup", "a stew", "b stew", "a tart", "b tart",
        "a soup", "b soup", "a stew", "b stew",
    ])
    perfect.done and perfect.score == 8 and perfect.points == 1500
        and perfect.best_streak == 8 and grade(perfect) == "S"
        and restore(snapshot(perfect)) == { ..perfect, notice: "" }
        and Str.contains(view(play(0, ["a soup", "b soup", "a stew", "b stew", "a tart", "b tart", "a soup", "b soup"])), "clue: hearty")
        and play(0, ["a tart", "b tart"]).streak == 0
        and Str.contains(play(0, ["a tart", "b tart"]).notice, "Burned")
}

# Lane UB: solo CPU cook, next shift, hint, goal/danger, invalid feedback.
expect {
    solo_game = update(init(0), 1, "solo")
    one = update(solo_game, 1, "soup")
    solo_game.solo and one.baked == 1 and one.score == 1 and one.round == 2
        and restore(snapshot(one)) == { ..one, notice: "" }
        and update(one, 1, "reset").solo
}
expect {
    finished = play(0, ["a soup", "b soup", "a stew", "b stew", "a tart", "b tart", "a soup", "b soup", "a stew", "b stew", "a tart", "b tart", "a soup", "b soup", "a stew", "b stew"])
    nxt = update(finished, 1, "next")
    finished.done and nxt.seed == 1 and !nxt.done and nxt.round == 1
        and update(init(0), 1, "next").active == 0
        and Str.contains(view(finished), "[Next] new shift")
}
expect Str.contains(update(init(0), 1, "hint").notice, "Hint costs 25")
    and update(init(0), 1, "hint").points == 0
expect {
    earned = play(0, ["a soup", "b soup"])
    hinted = update(earned, 1, "[Hint]")
    earned.points == 100 and hinted.points == 75
        and Str.contains(hinted.notice, "Hint: hearty means Stew")
        and update(hinted, 1, "HINT") == hinted
}
expect Str.contains(update(init(0), 1, "pizza").notice, "Choose Soup")
    and Str.contains(view(init(0)), "Goal: match 6/8")
    and Str.contains(view(play(0, ["a tart", "b tart", "a soup", "b soup", "a tart", "b tart"])), "DANGER")

# Arcade pass: every declared button works verbatim, capitals and brackets
# included, and the mode button names the mode it switches to.
expect {
    swapped = update(init(0), 1, "[Swap]")
    soloed = update(init(0), 1, "[Solo]")
    duoed = update(soloed, 1, "[Duo]")
    swapped.active == 1 and soloed.solo and !duoed.solo
        and update(init(0), 1, "SOUP").claim_a == 0
        and update(init(0), 1, "A SOUP").claim_a == 0
        and update(init(0), 1, "[B 1]").claim_b == 1
        and update(init(0), 1, "[Tab]").active == 1
        and update(init(0), 1, "[0]").claim_a == 0
        and Str.contains(view(init(0)), "Buttons: [Soup] [Stew] [Tart] [Swap] [Hint] [Solo] [Reset]")
        and Str.contains(view(soloed), "[Duo]")
}

# Arcade pass: refused input explains itself instead of dropping silently;
# cook mode locks after ticket one; empty keepalives drop nothing.
expect {
    one = update(init(0), 1, "a soup")
    repeat = update(one, 1, "a stew")
    swap_locked = update(one, 1, "[Swap]")
    mode_locked = update(play(0, ["a soup", "b soup"]), 1, "solo")
    one.claim_a == 0 and repeat.claim_a == 0 and repeat.baked == 0
        and Str.contains(repeat.notice, "already locked")
        and Str.contains(swap_locked.notice, "already locked")
        and Str.contains(mode_locked.notice, "locks once") and !mode_locked.solo
        and Str.contains(view(one), "Buttons: [Soup] [Stew] [Tart] [Hint] [Reset]")
        and update(one, 1, "") == one
        and Str.contains(update(init(0), 1, "next").notice, "unlocks")
}

# Arcade pass: compact layout keeps the rush clue (no leaked dish name),
# the goal/danger line and the declared buttons.
expect {
    rush = play(0, ["a soup", "b soup", "a stew", "b stew", "a tart", "b tart", "a soup", "b soup"])
    compact = layout(rush, 40, 16)
    rush.round == 5 and Str.contains(compact, "clue: hearty")
        and Str.contains(compact, "Ticket: Stew") == Bool.False
        and Str.contains(compact, "Goal: match 6/8")
        and Str.contains(compact, "Buttons:")
}

# Arcade pass WIN completion: a perfect shift typed through the declared
# buttons/capitals wins, grades S, and [Next]/[Reset] work verbatim after.
expect {
    won = play(0, ["[Soup]", "SOUP", "[Stew]", "stew", "[Tart]", "tart", "soup", "Soup", "stew", "Stew", "tart", "Tart", "soup", "soup", "stew", "stew"])
    won.done and won.score == 8 and won.burnt == 0 and grade(won) == "S"
        and Str.contains(view(won), "YOU WIN")
        and Str.contains(view(won), "Buttons: [Next] [Reset]")
        and Str.contains(layout(won, 40, 16), "YOU WIN")
        and Str.contains(records(won), "\"outcome\":\"service_saved\"")
        and update(won, 1, "[Next]").seed == 1 and !update(won, 1, "[Next]").done
        and update(won, 1, "[Reset]").seed == 0 and !update(won, 1, "[Reset]").done
        and Str.contains(update(won, 1, "soup").notice, "Service complete")
}

# Arcade pass LOSE completion: disagreeing on every ticket burns all eight,
# grades C, records service_failed, and restart still works verbatim.
expect {
    lost = play(0, ["a soup", "b stew", "a soup", "b stew", "a soup", "b stew", "a soup", "b stew", "a soup", "b stew", "a soup", "b stew", "a soup", "b stew", "a soup", "b stew"])
    lost.done and lost.score == 0 and lost.burnt == 8 and lost.points == 0 and grade(lost) == "C"
        and Str.contains(view(lost), "YOU LOSE")
        and Str.contains(layout(lost, 40, 16), "Buttons: [Next] [Reset]")
        and Str.contains(records(lost), "\"outcome\":\"service_failed\"")
        and update(lost, 1, "Next").seed == 1 and update(lost, 1, "Next").round == 1
        and update(lost, 1, "Reset").seed == 0 and update(lost, 1, "Reset").burnt == 0
}

# Arcade pass solo WIN completion: the CPU is fooled once in the rush
# rounds (7/8 still saves the service) and reset/next keep the solo setup.
expect {
    solo_won = play(0, ["[Solo]", "soup", "stew", "tart", "soup", "stew", "tart", "soup", "stew"])
    solo_won.done and solo_won.solo and solo_won.score == 7 and solo_won.burnt == 1
        and Str.contains(view(solo_won), "YOU WIN")
        and update(solo_won, 1, "[Next]").solo
        and update(solo_won, 1, "[Reset]").solo
        and restore(snapshot(solo_won)) == { ..solo_won, notice: "" }
}

# Arcade pass: tampered saves cannot mint points or park a solo claim,
# while a legacy version-1 save still restores as two-cook.
expect {
    minted = restore("{\"version\":3,\"seed\":0,\"round\":1,\"score\":0,\"burnt\":0,\"baked\":0,\"claim_a\":9,\"claim_b\":9,\"active\":0,\"points\":2000,\"streak\":0,\"best_streak\":0,\"solo\":0}")
    parked = restore("{\"version\":3,\"seed\":0,\"round\":1,\"score\":0,\"burnt\":0,\"baked\":0,\"claim_a\":0,\"claim_b\":9,\"active\":1,\"points\":0,\"streak\":0,\"best_streak\":0,\"solo\":1}")
    legacy = restore("{\"version\":1,\"seed\":5,\"round\":2,\"score\":1,\"burnt\":0,\"baked\":1,\"claim_a\":9,\"claim_b\":9,\"active\":0}")
    minted == init(0) and parked == init(0)
        and legacy.seed == 5 and legacy.round == 2 and legacy.score == 1 and !legacy.solo
}
