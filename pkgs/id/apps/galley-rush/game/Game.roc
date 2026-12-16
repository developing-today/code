import lib.RocJson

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
}

## No clock subscription: every key, touch or line command is one manual step.
update : Model, U64, Str -> Model
update = |model, _pid, raw| {
    event = trim_ascii(raw)
    if event == "reset" or event == "RESET" or event == "r" or event == "R" {
        init(model.seed)
    } else if model.done {
        model
    } else if event == "tab" or event == "next" or event == "p" {
        { ..model, active: 1 - model.active }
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
                } else {
                    model
                }
            }
        }
    }
}

record_claim : Model, U64, U64 -> Model
record_claim = |model, cook, recipe| {
    if recipe > 2 {
        model
    } else if cook == 0 and model.claim_a == claim_none {
        after_a = { ..model, claim_a: recipe, active: 1 }
        settle(after_a)
    } else if cook == 1 and model.claim_b == claim_none {
        after_b = { ..model, claim_b: recipe, active: 0 }
        settle(after_b)
    } else {
        model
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
        }
    }
}

## Ticket values: 0 soup, 1 stew, 2 tart. Rotating from the saved seed
## keeps every replay deterministic without host entropy or a clock.
ticket : Model -> U64
ticket = |model| (model.seed + model.round - 1) % 3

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
    if event == "a 0" or event == "a soup" or event == "A soup" {
        { valid: Bool.True, cook: 0, recipe: 0 }
    } else if event == "a 1" or event == "a stew" or event == "A stew" {
        { valid: Bool.True, cook: 0, recipe: 1 }
    } else if event == "a 2" or event == "a tart" or event == "A tart" {
        { valid: Bool.True, cook: 0, recipe: 2 }
    } else if event == "b 0" or event == "b soup" or event == "B soup" {
        { valid: Bool.True, cook: 1, recipe: 0 }
    } else if event == "b 1" or event == "b stew" or event == "B stew" {
        { valid: Bool.True, cook: 1, recipe: 1 }
    } else if event == "b 2" or event == "b tart" or event == "B tart" {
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
        is_release = string_field(doc, "type") == "pointer" and string_field(doc, "event") == "release"
        is_click = is_release and string_field(doc, "button") == "primary" and bool_field(doc, "is_click")
        x = u64_field(doc, "x")
        y = u64_field(doc, "y")
        if is_click and y == 2 and x <= 2 { x } else { claim_none }
    }
    Err(_) => claim_none
}

view : Model -> Str
view = |model| {
    if model.done {
        "GALLEY RUSH — service complete\nBaked: ${model.baked.to_str()}  matched tickets: ${model.score.to_str()}  burned: ${model.burnt.to_str()}\n${result_summary(model)}\nPress R to reset."
    } else {
        ticket_name = recipe_name(ticket(model))
        a_status = if model.claim_a == claim_none { "ready" } else { "locked" }
        b_status = if model.claim_b == claim_none { "ready" } else { "locked" }
        active_name = if model.active == 0 { "Cook A" } else { "Cook B" }
        "GALLEY RUSH — Round ${model.round.to_str()}/${round_limit.to_str()}\nTicket: ${ticket_name}  |  oven: one dish per round\n[0] Soup    [1] Stew    [2] Tart\nCook A: ${a_status}    Cook B: ${b_status}\n${active_name}, choose 0/1/2 (Tab swaps cooks)\nMatched: ${model.score.to_str()}  Burned: ${model.burnt.to_str()}  Baked: ${model.baked.to_str()}\nR resets the shift."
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
        "Galley Rush complete\nMatched ${model.score.to_str()}  Burned ${model.burnt.to_str()}\nPress R to reset."
    } else {
        a_status = if model.claim_a == claim_none { "ready" } else { "locked" }
        b_status = if model.claim_b == claim_none { "ready" } else { "locked" }
        active_name = if model.active == 0 { "Cook A" } else { "Cook B" }
        "Galley Rush ${model.round.to_str()}/${round_limit.to_str()}\nTicket: ${recipe_name(ticket(model))}\n0 Soup  1 Stew  2 Tart\nA ${a_status}  B ${b_status}\n${active_name}: choose 0/1/2\nMatched ${model.score.to_str()}  Burned ${model.burnt.to_str()}\nR resets"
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
        { key: "version", value: RocJson.Number("1") },
        { key: "seed", value: RocJson.Number(model.seed.to_str()) },
        { key: "round", value: RocJson.Number(model.round.to_str()) },
        { key: "score", value: RocJson.Number(model.score.to_str()) },
        { key: "burnt", value: RocJson.Number(model.burnt.to_str()) },
        { key: "baked", value: RocJson.Number(model.baked.to_str()) },
        { key: "claim_a", value: RocJson.Number(model.claim_a.to_str()) },
        { key: "claim_b", value: RocJson.Number(model.claim_b.to_str()) },
        { key: "active", value: RocJson.Number(model.active.to_str()) },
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
        done = baked == round_limit
        valid = Str.count_utf8_bytes(text) <= 256
            and version == 1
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
            { seed, round, score, burnt, baked, claim_a, claim_b, active, done }
        }
    }
    Err(_) => init(0)
}

recipe_name : U64 -> Str
recipe_name = |recipe|
    if recipe == 0 { "Soup" } else if recipe == 1 { "Stew" } else { "Tart" }

field = |value, key| match RocJson.get(value, key) {
    Ok(found) => found
    Err(_) => RocJson.Null
}

string_field : RocJson, Str -> Str
string_field = |value, key| match RocJson.as_string(field(value, key)) {
    Ok(text) => text
    Err(_) => ""
}

bool_field : RocJson, Str -> Bool
bool_field = |value, key| match RocJson.as_bool(field(value, key)) {
    Ok(result) => result
    Err(_) => Bool.False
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

bytes_to_str : List(U8), Str -> Str
bytes_to_str = |bytes, fallback| match Str.from_utf8(bytes) {
    Ok(text) => text
    Err(_) => fallback
}

trim_ascii : Str -> Str
trim_ascii = |text| {
    bytes = Str.to_utf8(text)
    trimmed = trim_end(trim_start(bytes))
    bytes_to_str(trimmed, "")
}

trim_start : List(U8) -> List(U8)
trim_start = |bytes| match List.first(bytes) {
    Ok(b) => if b == 32 or b == 9 or b == 10 or b == 13 { trim_start(List.drop_first(bytes, 1)) } else { bytes }
    Err(_) => []
}

trim_end : List(U8) -> List(U8)
trim_end = |bytes| match List.last(bytes) {
    Ok(b) => if b == 32 or b == 9 or b == 10 or b == 13 { trim_end(List.drop_last(bytes, 1)) } else { bytes }
    Err(_) => []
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
expect restore("{\"version\":2}") == init(0)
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
