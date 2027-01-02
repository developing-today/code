import lib.RocJson
import lib.RocText
import primitives.Cohort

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
    level : U64,
    debt : U64,
    hints : U64,
    restarts : U64,
    hint_round : U64,
    wave : U64,
    carry_points : U64,
    endless : Bool,
    difficulty : Str,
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
    level: 1,
    debt: 0,
    hints: 0,
    restarts: 0,
    hint_round: 0,
    wave: 1,
    carry_points: 0,
    endless: Bool.False,
    difficulty: "normal",
}

## Win target / rush start escalate with level (win -> level up on Next,
## loss -> level down, floor 1); level 1 is the original 6-of-8, rush at 5.
target : Model -> U64
target = |model| if model.level >= 3 { 7 } else { 6 }

rush_start : Model -> U64
rush_start = |model| if model.level >= 3 { 3 } else if model.level == 2 { 4 } else { 5 }

## Hints are capped at two per shift and escalate 25 -> 75 pts.
hint_cost : Model -> U64
hint_cost = |model| if model.hints == 0 { 25 } else { 75 }

hint_spent : Model -> U64
hint_spent = |model| if model.hints == 0 { 0 } else if model.hints == 1 { 25 } else { 100 }

can_hint : Model -> Bool
can_hint = |model| model.hints < 2 and model.hint_round != model.round and model.points >= hint_cost(model)

## Debt is penalty carried across a mid-shift Reset (hint spend + restart
## charge); it is subtracted from points for grading and only cleared by
## finishing a shift and taking Next, where the grade already paid it.
effective_points : Model -> U64
effective_points = |model| if model.points > model.debt { model.points - model.debt } else { 0 }

restart_charge : Model -> U64
restart_charge = |model|
    if !model.done and model.baked == 0 and model.hints == 0 and model.claim_a == claim_none and model.claim_b == claim_none {
        0
    } else if model.restarts >= 3 {
        300
    } else {
        150 + 50 * model.restarts
    }

restart_shift : Model -> Model
restart_shift = |model| {
    charge = restart_charge(model)
    carried = if model.done { charge } else { model.debt + hint_spent(model) + charge }
    {
        ..init(model.seed),
        solo: model.solo,
        level: model.level,
        debt: if carried > 1500 { 1500 } else { carried },
        restarts: if charge == 0 or model.restarts >= 99 { model.restarts } else { model.restarts + 1 },
        notice: if charge == 0 { "" } else { "Shift restarted: ${charge.to_str()} pt restart charge carried as debt — replaying a known seed is not free." },
    }
}

next_shift : Model -> Model
next_shift = |model| {
    won_shift = model.score >= target(model)
    new_level = if won_shift {
        if model.level >= 5 { 5 } else { model.level + 1 }
    } else if model.level > 1 {
        model.level - 1
    } else {
        1
    }
    {
        ..init(model.seed + 1),
        solo: model.solo,
        level: new_level,
        notice: if won_shift { "Level ${new_level.to_str()}: rush rounds start earlier${if new_level == 3 { " and the target rises to 7/8" } else { "" }}." } else { "Level ${new_level.to_str()}: service eases after a loss." },
    }
}

## No clock subscription: every key, touch or line command is one manual step.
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
id_cohort_base_update = |model, _pid, raw| {
    event = canonical(raw)
    if event == "" {
        # Empty line / keepalive: never drops a pending claim or a paid hint.
        model
    } else if event == "reset" or event == "r" {
        restart_shift(model)
    } else if event == "endless" or event == "e" {
        if model.done and model.score >= target(model) {
            next_lvl = if model.level >= 5 { 5 } else { model.level + 1 }
            next_w = model.wave + 1
            banked = model.carry_points + model.points
            {
                ..init(model.seed + 1),
                solo: model.solo,
                level: next_lvl,
                wave: next_w,
                carry_points: banked,
                best_streak: model.best_streak,
                endless: Bool.True,
                notice: "Endless Shift ${next_w.to_str()} (Level ${next_lvl.to_str()})! ${banked.to_str()} pts banked.",
            }
        } else {
            { ..model, endless: !model.endless, notice: if !model.endless { "Endless mode ON: passing a shift launches a harder dinner rush keeping points." } else { "Endless mode OFF." } }
        }
    } else if model.done and (event == "next" or event == "n") {
        next_shift(model)
    } else if model.done {
        # Pointer presses/drags stay silent; typed play gets directions.
        if Str.starts_with(event, "{") { model }
        else { { ..model, notice: "ERROR: Service complete — [Next] new shift or [Reset] replay this seed. Nothing changed." } }
    } else if event == "next" or event == "n" {
        { ..model, notice: "ERROR: Next shift unlocks after ticket ${round_limit.to_str()} — finish this service first. Nothing changed." }
    } else if event == "solo" or event == "duo" {
        # Cook mode is setup, not a mid-shift dodge: solo's CPU is reliable
        # early but foolable in rush rounds, so switching after ticket one
        # would let a player take both halves of the bargain.
        if model.baked > 0 or model.claim_a != claim_none or model.claim_b != claim_none {
            { ..model, notice: "ERROR: Cook mode locks once service starts — [Reset] to change it. Nothing changed." }
        } else if event == "duo" {
            { ..model, solo: Bool.False, notice: "Two cooks: both lock a dish." }
        } else {
            { ..model, solo: !model.solo, notice: if model.solo { "Two cooks: both lock a dish." } else { "Solo: the CPU cook locks with you (rush clues can fool it)." } }
        }
    } else if event == "hint" or event == "h" {
        if model.hint_round == model.round {
            { ..model, notice: "ERROR: Hint already bought for this ticket — no second charge. Nothing changed." }
        } else if model.hints >= 2 {
            { ..model, notice: "ERROR: Hint cap reached (2 per shift). Nothing changed." }
        } else if model.points < hint_cost(model) {
            { ..model, notice: "ERROR: Hint costs ${hint_cost(model).to_str()} pts — you have ${model.points.to_str()}. Match a ticket first. Nothing changed." }
        } else {
            {
                ..model,
                points: model.points - hint_cost(model),
                hints: model.hints + 1,
                hint_round: model.round,
                notice: "Hint: ${ticket_clue(ticket(model))} means ${recipe_name(ticket(model))}. (-${hint_cost(model).to_str()} pts, hint ${(model.hints + 1).to_str()}/2)",
            }
        }
    } else if event == "tab" or event == "swap" or event == "p" {
        # A cook who has locked a dish is done until the round settles.
        if model.claim_a == claim_none and model.claim_b == claim_none {
            { ..model, active: 1 - model.active }
        } else {
            { ..model, notice: "ERROR: A cook already locked — the other cook must choose Soup, Stew or Tart. Nothing changed." }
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
                    { ..model, notice: "ERROR: '${event}' is not a command — Choose Soup, Stew or Tart (0/1/2), Tab swaps cook, Hint helps. Nothing changed." }
                }
            }
        }
    }
}

## The CPU cook reads the ticket name in early rounds and the clue in
## rush rounds, where one seed in three fools it into the next dish.
cpu_recipe : Model -> U64
cpu_recipe = |model|
    if model.round < rush_start(model) { ticket(model) }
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
        { ..model, notice: "ERROR: Cook A already locked — Cook B, choose Soup, Stew or Tart. Nothing changed." }
    } else {
        { ..model, notice: "ERROR: Cook B already locked — Cook A, choose Soup, Stew or Tart. Nothing changed." }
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
        next_score = model.score + gained
        next_points = model.points + earned
        next_best = if streak > model.best_streak { streak } else { model.best_streak }
        if finished and model.endless and next_score >= target(model) {
            next_lvl = if model.level >= 5 { 5 } else { model.level + 1 }
            next_w = model.wave + 1
            banked = model.carry_points + next_points
            {
                ..init(model.seed + 1),
                solo: model.solo,
                level: next_lvl,
                wave: next_w,
                carry_points: banked,
                best_streak: next_best,
                endless: Bool.True,
                notice: "Shift saved! Endless Shift ${next_w.to_str()} (Level ${next_lvl.to_str()}, target ${target({ ..model, level: next_lvl }).to_str()}/8) - ${banked.to_str()} pts banked!",
            }
        } else {
            {
                ..model,
                round: if finished { model.round } else { model.round + 1 },
                score: next_score,
                burnt: model.burnt + burned,
                baked: model.baked + 1,
                claim_a: claim_none,
                claim_b: claim_none,
                active: 0,
                done: finished,
                points: next_points,
                streak,
                best_streak: next_best,
                notice: if won { "Matched ${recipe_name(ticket(model))}! +${earned.to_str()} pts${if streak >= 2 { "  COMBO x${streak.to_str()}" } else { "" }}" } else { "Burned — ticket was ${recipe_name(ticket(model))}. Streak lost." },
            }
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
    need = target(model)
    if model.score + left < need { "Goal: match ${need.to_str()}/${round_limit.to_str()} (level ${model.level.to_str()}) — DANGER: out of reach, play for points." }
    else if model.score + left == need { "Goal: match ${need.to_str()}/${round_limit.to_str()} (level ${model.level.to_str()}) — DANGER: every remaining ticket must match." }
    else { "Goal: match ${need.to_str()}/${round_limit.to_str()} tickets to save the service (level ${model.level.to_str()}). DANGER: a mismatch burns the only oven slot and the streak." }
}


## Declared buttons are state-aware and every label works verbatim:
## no [Swap]/[Solo] once a cook has locked or service has started, no
## [Hint] when unaffordable / already bought this ticket / capped, and
## the mode button names the mode it switches to ([Solo] vs [Duo]).
buttons_line : Model -> Str
buttons_line = |model|
    if model.done {
        "Buttons: [Next] [Reset]"
    } else {
        no_claim = model.claim_a == claim_none and model.claim_b == claim_none
        swap_btn = if no_claim { " [Swap]" } else { "" }
        hint_btn = if can_hint(model) { " [Hint]" } else { "" }
        mode_btn = if no_claim and model.baked == 0 {
            if model.solo { " [Duo]" } else { " [Solo]" }
        } else {
            ""
        }
        "Buttons: [Soup] [Stew] [Tart]${swap_btn}${hint_btn}${mode_btn} [Reset]"
    }

view : Model -> Str
view = |model| {
    if model.done {
        "${if model.score >= target(model) { "YOU WIN" } else { "YOU LOSE" }} — GALLEY RUSH service complete\nBaked: ${model.baked.to_str()}  matched tickets: ${model.score.to_str()}  burned: ${model.burnt.to_str()}  points: ${effective_points(model).to_str()} (raw ${model.points.to_str()}, debt ${model.debt.to_str()})  level: ${model.level.to_str()}  best streak: ${model.best_streak.to_str()}  grade: ${grade(model)}\n${result_summary(model)}\n${buttons_line(model)}  ([Next] new shift, [Reset] replay this seed)"
    } else {
        ticket_name = if model.round >= rush_start(model) { "clue: ${ticket_clue(ticket(model))} (rush round — name it from the clue)" } else { recipe_name(ticket(model)) }
        a_status = if model.claim_a == claim_none { "ready" } else { "locked" }
        b_status = if model.claim_b == claim_none { "ready" } else { "locked" }
        active_name = if model.active == 0 { "Cook A" } else { "Cook B" }
        mode = if model.solo { "Solo (CPU cook)" } else { "Two cooks" }
        "GALLEY RUSH — Round ${model.round.to_str()}/${round_limit.to_str()}\nTicket: ${ticket_name}  |  oven: one dish per round\n0 Soup    1 Stew    2 Tart    Tab swaps cook    R resets (charged once service starts)    Hint ${hint_cost(model).to_str()} pts, max 2/shift\n${buttons_line(model)}\nCook A: ${a_status}    Cook B: ${b_status}    Mode: ${mode}\n${active_name}, choose 0/1/2 (Tab swaps cooks)\nMatched: ${model.score.to_str()}  Burned: ${model.burnt.to_str()}  Points: ${model.points.to_str()}  Debt: ${model.debt.to_str()}  Hints: ${model.hints.to_str()}/2  Streak: ${model.streak.to_str()}\n${goal_line(model)}\n${model.notice}"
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
        "${if model.score >= target(model) { "YOU WIN" } else { "YOU LOSE" }} — Galley Rush complete\nMatched ${model.score.to_str()}  Burned ${model.burnt.to_str()}  Points ${effective_points(model).to_str()} Debt ${model.debt.to_str()} Level ${model.level.to_str()}  grade: ${grade(model)}\n${result_summary(model)}\n${buttons_line(model)}"
    } else {
        # Same rush clue, goal/danger and notice as the full view: a narrow
        # layout must not leak the dish name or hide why input was refused.
        # The recipe row stays on line 3 (y=2) for touch clicks.
        ticket_name = if model.round >= rush_start(model) { "clue: ${ticket_clue(ticket(model))} (rush round)" } else { recipe_name(ticket(model)) }
        a_status = if model.claim_a == claim_none { "ready" } else { "locked" }
        b_status = if model.claim_b == claim_none { "ready" } else { "locked" }
        active_name = if model.active == 0 { "Cook A" } else { "Cook B" }
        mode = if model.solo { "Solo" } else { "Two cooks" }
        "Galley Rush ${model.round.to_str()}/${round_limit.to_str()}\nTicket: ${ticket_name}\n0 Soup  1 Stew  2 Tart\nA ${a_status}  B ${b_status}  ${mode}\n${active_name}: choose 0/1/2\nMatched ${model.score.to_str()}  Burned ${model.burnt.to_str()}  Points ${model.points.to_str()}  Debt ${model.debt.to_str()}  Streak ${model.streak.to_str()}\n${goal_line(model)}\n${model.notice}\n${buttons_line(model)}"
    }

wants : Model -> Str
wants = |_model| "{}"

result_outcome : Model -> Str
result_outcome = |model|
    if !model.done {
        "in_progress"
    } else if model.score >= target(model) {
        "service_saved"
    } else {
        "service_failed"
    }

result_summary : Model -> Str
result_summary = |model|
    if model.score >= target(model) {
        "Service saved: ${model.score.to_str()} tickets matched (target ${target(model).to_str()}/${round_limit.to_str()}, level ${model.level.to_str()}). Next escalates the level."
    } else {
        "Service missed: ${model.score.to_str()} of ${round_limit.to_str()} tickets matched (target ${target(model).to_str()}). Next eases the level; Reset replays this seed for a restart charge."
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
        { key: "round", value: RocJson.Number(model.round.to_str()) },
        { key: "score", value: RocJson.Number(model.score.to_str()) },
        { key: "burnt", value: RocJson.Number(model.burnt.to_str()) },
        { key: "points", value: RocJson.Number(model.points.to_str()) },
        { key: "best_streak", value: RocJson.Number(model.best_streak.to_str()) },
        { key: "baked", value: RocJson.Number(model.baked.to_str()) },
        { key: "active_cook", value: RocJson.String(if model.active == 0 { "A" } else { "B" }) },
        { key: "ticket", value: RocJson.String(if model.round >= rush_start(model) and !model.done { "clue: ${ticket_clue(ticket(model))}" } else { recipe_name(ticket(model)) }) },
        { key: "level", value: RocJson.Number(model.level.to_str()) },
        { key: "target", value: RocJson.Number(target(model).to_str()) },
        { key: "debt", value: RocJson.Number(model.debt.to_str()) },
        { key: "effective_points", value: RocJson.Number(effective_points(model).to_str()) },
        { key: "hints", value: RocJson.Number(model.hints.to_str()) },
        { key: "restarts", value: RocJson.Number(model.restarts.to_str()) },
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
    base = encode_or_crash(
        RocJson.Object([
            { key: "version", value: RocJson.Number("4") },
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
            { key: "level", value: RocJson.Number(model.level.to_str()) },
            { key: "debt", value: RocJson.Number(model.debt.to_str()) },
            { key: "hints", value: RocJson.Number(model.hints.to_str()) },
            { key: "restarts", value: RocJson.Number(model.restarts.to_str()) },
            { key: "hint_round", value: RocJson.Number(model.hint_round.to_str()) },
        ]),
    )
    if model.endless or model.wave > 1 or model.carry_points > 0 {
        e_flag = if model.endless { "1" } else { "0" }
        "${base}|E${e_flag}:${model.wave.to_str()}:${model.carry_points.to_str()}"
    } else {
        base
    }
}

restore : Str -> Model
restore = |id_rest_text| {
    diff = id_parse_snap_difficulty(id_rest_text)
    restored = id_raw_restore(id_strip_snap_difficulty(id_rest_text))
    if diff == "normal" { restored } else { { ..restored, difficulty: diff } }
}

id_raw_restore : Str -> Model
id_raw_restore = |raw_text| {
    split = Str.split_on(raw_text, "|E")
    text = List.get(split, 0) ?? raw_text
    has_e = List.len(split) == 2
    e_parts = Str.split_on(List.get(split, 1) ?? "", ":")
    e_flag = has_e and (List.get(e_parts, 0) ?? "0") == "1"
    e_wave = match U64.from_str(List.get(e_parts, 1) ?? "1") {
        Ok(v) => if v == 0 { 1 } else { v }
        Err(_) => 1
    }
    e_carry = match U64.from_str(List.get(e_parts, 2) ?? "0") {
        Ok(v) => v
        Err(_) => 0
    }
    match RocJson.decode(text) {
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
            solo = version >= 3 and u64_field(doc, "solo") == 1
            level = if version >= 4 { u64_field(doc, "level") } else { 1 }
            debt = if version >= 4 { u64_field(doc, "debt") } else { 0 }
            hints = if version >= 4 { u64_field(doc, "hints") } else { 0 }
            restarts = if version >= 4 { u64_field(doc, "restarts") } else { 0 }
            hint_round = if version >= 4 { u64_field(doc, "hint_round") } else { 0 }
            spent = if hints == 0 { 0 } else if hints == 1 { 25 } else { 100 }
            done = baked == round_limit
            valid = Str.count_utf8_bytes(text) <= 512
                and (version == 1 or version == 2 or version == 3 or version == 4)
                and (version < 3 or u64_field(doc, "solo") <= 1)
                and level >= 1 and level <= 5 and debt <= 1500 and hints <= 2
                and restarts <= 99 and hint_round <= round_limit
                and (hints > 0 or hint_round == 0)
                and points + spent <= (if score == 0 { 0 } else { 100 * score + 25 * score * (score - 1) / 2 })
                and streak <= score and (has_e or best_streak <= score) and best_streak >= streak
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
                { seed, round, score, burnt, baked, claim_a, claim_b, active, done, points, streak, best_streak, notice: "", solo, level, debt, hints, restarts, hint_round, wave: if has_e { e_wave } else { 1 }, carry_points: if has_e { e_carry } else { 0 }, endless: e_flag, difficulty: "normal" }
            }
        }
        Err(_) => init(0)
    }
}

ticket_clue : U64 -> Str
ticket_clue = |recipe|
    if recipe == 0 { "brothy" } else if recipe == 1 { "hearty" } else { "sweet" }

grade : Model -> Str
grade = |model| {
    eff = effective_points(model)
    if model.done and model.score < target(model) {
        # A loss is capped low no matter how many points were banked.
        if model.score + 1 >= target(model) { "D" } else { "F" }
    } else if eff >= 1450 { "S" } else if eff >= 1100 { "A" } else if eff >= 750 { "B" } else { "C" }
}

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
expect Str.contains(view(init(0)), "Cook A") and Str.contains(view(init(0)), "2 Tart")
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
        and update(hinted, 1, "HINT").points == 75 and Str.contains(update(hinted, 1, "HINT").notice, "ERROR")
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
        and Str.contains(view(init(0)), "Buttons: [Soup] [Stew] [Tart] [Swap] [Solo] [Reset]")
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
        and Str.contains(view(one), "Buttons: [Soup] [Stew] [Tart] [Reset]")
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
# grades F, records service_failed, and restart still works verbatim.
expect {
    lost = play(0, ["a soup", "b stew", "a soup", "b stew", "a soup", "b stew", "a soup", "b stew", "a soup", "b stew", "a soup", "b stew", "a soup", "b stew", "a soup", "b stew"])
    lost.done and lost.score == 0 and lost.burnt == 8 and lost.points == 0 and grade(lost) == "F"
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

# AAA pass: junk / wrong-arity input is a loud ERROR with zero gameplay
# change — "reset now" must not reset and "hint now" must not charge.
expect {
    base = play(0, ["a soup", "b soup"])
    junk = update(base, 1, "soup extra")
    junk_reset = update(base, 1, "reset now")
    junk_hint = update(base, 1, "hint now")
    Str.contains(junk.notice, "ERROR") and junk.score == base.score
        and junk.points == 100 and junk.baked == 1 and junk.round == 2
        and junk.claim_a == claim_none and junk.debt == 0
        and junk_reset.round == 2 and junk_reset.points == 100
        and Str.contains(junk_reset.notice, "ERROR")
        and junk_hint.hints == 0 and junk_hint.points == 100
        and Str.contains(update(base, 1, "quit").notice, "ERROR")
}

# AAA pass: Buttons rows are verbatim and state-aware — no [Hint] when
# unaffordable or already bought this ticket, no [Swap]/[Solo] once locked.
expect {
    earned = play(0, ["a soup", "b soup"])
    hinted = update(earned, 1, "[Hint]")
    claimed = update(earned, 1, "[Soup]")
    Str.contains(view(init(0)), "[Hint]") == Bool.False
        and Str.contains(view(earned), "Buttons: [Soup] [Stew] [Tart] [Swap] [Hint] [Reset]")
        and hinted.points == 75 and Str.contains(view(hinted), "[Hint]") == Bool.False
        and Str.contains(view(claimed), "[Swap]") == Bool.False
        and Str.contains(view(claimed), "[Solo]") == Bool.False
        and update(claimed, 1, "[Stew]").baked == 2
}

# AAA pass: hints escalate 25 -> 75 and cap at two per shift.
expect {
    two = play(0, ["a soup", "b soup", "a stew", "b stew"])
    h1 = update(two, 1, "hint")
    t2 = update(update(h1, 1, "a tart"), 1, "b tart")
    h2 = update(t2, 1, "hint")
    s2 = update(update(h2, 1, "a soup"), 1, "b soup")
    h3 = update(s2, 1, "hint")
    two.points == 225 and h1.points == 200 and t2.points == 350
        and h2.points == 275 and h2.hints == 2 and s2.points == 450
        and h3.points == 450 and Str.contains(h3.notice, "cap")
        and restore(snapshot(h2)) == { ..h2, notice: "" }
}

# AAA pass: Reset after buying a hint carries the hint spend plus a 150 pt
# restart charge as debt, so replaying the known seed cannot grade S.
# An untouched shift still resets free (mode setup).
expect {
    earned = play(0, ["a soup", "b soup"])
    hinted = update(earned, 1, "hint")
    reset1 = update(hinted, 1, "[Reset]")
    replay = List.fold(["a soup", "b soup", "a stew", "b stew", "a tart", "b tart", "a soup", "b soup", "a stew", "b stew", "a tart", "b tart", "a soup", "b soup", "a stew", "b stew"], reset1, |m, a| update(m, 0, a))
    reset1.debt == 175 and reset1.restarts == 1 and reset1.points == 0 and reset1.score == 0
        and replay.done and replay.points == 1500 and effective_points(replay) == 1325
        and grade(replay) == "A"
        and update(init(0), 1, "[Reset]").debt == 0
        and restore(snapshot(reset1)) == { ..reset1, notice: "" }
}

# AAA pass: Next after a win escalates the level (earlier rush, then a
# 7/8 target); Next after a loss eases it; Reset after done is charged.
expect {
    won = play(0, ["a soup", "b soup", "a stew", "b stew", "a tart", "b tart", "a soup", "b soup", "a stew", "b stew", "a tart", "b tart", "a soup", "b soup", "a stew", "b stew"])
    lvl2 = update(won, 1, "[Next]")
    won2 = List.fold(["a stew", "b stew", "a tart", "b tart", "a soup", "b soup", "a stew", "b stew", "a tart", "b tart", "a soup", "b soup", "a stew", "b stew", "a tart", "b tart"], lvl2, |m, a| update(m, 0, a))
    lvl3 = update(won2, 1, "next")
    lost2 = List.fold(["a soup", "b stew", "a soup", "b stew", "a soup", "b stew", "a soup", "b stew", "a soup", "b stew", "a soup", "b stew", "a soup", "b stew", "a soup", "b stew"], lvl2, |m, a| update(m, 0, a))
    eased = update(lost2, 1, "next")
    replay_charge = update(won, 1, "[Reset]")
    lvl2.level == 2 and lvl2.seed == 1 and won2.done and won2.score == 8
        and lvl3.level == 3 and target(lvl3) == 7 and rush_start(lvl3) == 3
        and lost2.done and grade(lost2) == "F" and eased.level == 1
        and replay_charge.debt == 150 and replay_charge.level == 1
}

# AAA pass: forged v4 debt/level are rejected, a legacy v3 save restores
# with level-1/no-debt defaults, and records no longer leak the rush dish.
expect {
    forged_debt = restore("{\"version\":4,\"seed\":0,\"round\":1,\"score\":0,\"burnt\":0,\"baked\":0,\"claim_a\":9,\"claim_b\":9,\"active\":0,\"points\":0,\"streak\":0,\"best_streak\":0,\"solo\":0,\"level\":1,\"debt\":9999,\"hints\":0,\"restarts\":0,\"hint_round\":0}")
    forged_level = restore("{\"version\":4,\"seed\":0,\"round\":1,\"score\":0,\"burnt\":0,\"baked\":0,\"claim_a\":9,\"claim_b\":9,\"active\":0,\"points\":0,\"streak\":0,\"best_streak\":0,\"solo\":0,\"level\":99,\"debt\":0,\"hints\":0,\"restarts\":0,\"hint_round\":0}")
    legacy3 = restore("{\"version\":3,\"seed\":5,\"round\":2,\"score\":1,\"burnt\":0,\"baked\":1,\"claim_a\":9,\"claim_b\":9,\"active\":0,\"points\":100,\"streak\":1,\"best_streak\":1,\"solo\":0}")
    rush = play(0, ["a soup", "b soup", "a stew", "b stew", "a tart", "b tart", "a soup", "b soup"])
    forged_debt == init(0) and forged_level == init(0)
        and legacy3.level == 1 and legacy3.debt == 0 and legacy3.points == 100
        and Str.contains(records(rush), "clue: hearty")
        and Str.contains(records(rush), "\"ticket\":\"Stew\"") == Bool.False
}

# Endless mode auto-advances past a winning shift without stopping, banking points and escalating level/rush_start.
expect {
    e0 = update(init(0), 1, "endless")
    e2 = List.fold(["a soup", "b soup", "a stew", "b stew", "a tart", "b tart", "a soup", "b soup", "a stew", "b stew", "a tart", "b tart", "a soup", "b soup", "a stew", "b stew"], e0, |m, a| update(m, 0, a))
    restored = restore(snapshot(e2))
    e0.endless
        and !e2.done
        and e2.wave == 2
        and e2.level == 2
        and e2.carry_points > 0
        and rush_start(e2) < rush_start(init(0))
        and restored.endless
        and restored.wave == 2
        and restored.carry_points == e2.carry_points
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
