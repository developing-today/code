import kit.Commands
import kit.Panel
import lib.Ui
import graph.Graph
import lib.Line
import lib.RocJson
import lib.RocText

App := {}.{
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

    stdio_program : {
        init : U64 -> Model,
        update : Model, Str -> Model,
        view : Model -> Str,
    }
    stdio_program = {
        init: init,
        update: |m, line| update(m, 1, line),
        view: stdio_view,
    }
}

Preset : { name : Str, command : Str }

## `expr` is the last expression that parsed, as its command line, and
## `from` the moment after which runs are listed, in Unix seconds.
Model : {
    expr : Str,
    from : [Unset, At(U64)],
    tz_mins : I64,
    lines : List(Str),
    message : Str,
    ok : Bool,
    presets : List(Preset),
    pinned : Bool,
    ws_rev : U64,
    ws_history : List(Str),
    game_seed : U64,
    game_round : U64,
    game_score : I64,
    game_streak : U64,
    game_lives : U64,
    game_answer : U64,
    game_hint : U64,
    arc_level : U64,
    arc_score : U64,
    arc_lives : U64,
    arc_tries : U64,
    arc_status : U64,
    arc_hints : U64,
    arc_streak : U64,
    arc_pick : U64,
    meta_tier : U64,
    meta_debt : U64,
}

## A schedule: allowed values per field, indexed by value.
Spec : {
    seconds : List(Bool),
    minutes : List(Bool),
    hours : List(Bool),
    days : List(Bool),
    months : List(Bool),
    weekdays : List(Bool),
    years : List(Bool),
    rule : [Either, Both],
    dom_any : Bool,
    dow_any : Bool,
    timer : Bool,
}

title = "Cron & systemd Timer Explainer"
app_id = "cron-explain"
help = "Enter cron and five fields, like cron 0 9 * * 1-5, or cron @daily. Enter timer and a systemd OnCalendar line, like timer Mon..Fri *-*-* 09:00. Enter from, tz UTC|+HH:MM|-HH:MM, save <name>, schedules, presets, load <name>, unsave <name>, overlaps <from> <hours>, pin or unpin. Enter play for the 8-round arcade challenge: guess <n> or a bare number, + / - moves the pick (up/down = 10), enter commits it, one hint a round (15 debt), score, quit; next/again only after a win or loss. Enter challenge [seed] for a 5-round quiz: 1-4, answer <1-4> or guess <1-4>, hint (-25 points, 25 debt, at most 2 a round), next, quit. Hint debt and campaign tier survive quit, reset and restore; wins raise the tier, losses ease it. The Buttons row lists the exact commands accepted right now."

limit : U64
limit = 1024

max_presets : U64
max_presets = 16

max_history : U64
max_history = 16

wants : Model -> Str
wants = |_model| "{}"

view : Model -> Str
view = |model| layout(model, 80, 24)

panel : Model -> Panel.Data
panel = |model| { app_id, title, lines: model.lines, message: model.message, ok: model.ok }

layout : Model, U64, U64 -> Str
layout = |model, _w, _h| {
    level = if model.ok { "info" } else { "error" }
    rows = if List.is_empty(model.lines) { [Ui.text(model.message)] } else { List.append(List.map(model.lines, Ui.text), Ui.text(model.message)) }
    root = Ui.document([
        Ui.page(title, [
            Ui.heading(1, title),
            Ui.alert(level, model.message),
            Ui.panel("Schedule", rows),
            Ui.panel("Arcade challenge", [Ui.list("unordered", List.map(arcade_lines(model), Ui.item_text))]),
        ]),
    ])
    Ui.render_json(Ui.doc(title, root, game_actions(model)))
}

## Verbatim commands accepted in the current game state. The deck
## actions below, the text box and the terminal all drive these.
buttons_row : Model -> Str
buttons_row = |model| if model.arc_status == 1 {
    "Buttons: guess | + | - | up | down | enter | hint | score | quit | help | reset"
} else if model.game_round >= 1 and model.game_round <= 5 and model.game_answer != 0 {
    "Buttons: 1 | 2 | 3 | 4 | answer | guess | hint | next | score | quit | help | reset"
} else if model.game_round >= 1 and model.game_round <= 5 {
    "Buttons: next | score | quit | help | reset"
} else if model.arc_status != 0 {
    "Buttons: next | again | play | challenge | quiz | restart | quit | score | example | help | reset"
} else if model.game_round > 5 {
    "Buttons: next | play | challenge | quiz | restart | quit | score | example | help | reset"
} else {
    "Buttons: play | challenge | quiz | score | example | help | reset"
}

game_actions = |model| if model.arc_status == 1 {
    [Ui.action("guess", "guess", "guess"), Ui.action("plus", "+", "+"), Ui.action("minus", "-", "-"), Ui.action("up", "up", "up"), Ui.action("down", "down", "down"), Ui.action("enter", "enter", "enter"), Ui.action("hint", "hint", "hint"), Ui.action("score", "score", "score"), Ui.action("quit", "quit", "quit"), Ui.action("help", "help", "help"), Ui.action("reset", "reset", "reset")]
} else if model.game_round >= 1 and model.game_round <= 5 and model.game_answer != 0 {
    [Ui.action("one", "1", "1"), Ui.action("two", "2", "2"), Ui.action("three", "3", "3"), Ui.action("four", "4", "4"), Ui.action("hint", "hint", "hint"), Ui.action("next", "next", "next"), Ui.action("score", "score", "score"), Ui.action("quit", "quit", "quit"), Ui.action("help", "help", "help"), Ui.action("reset", "reset", "reset")]
} else if model.game_round >= 1 and model.game_round <= 5 {
    [Ui.action("next", "next", "next"), Ui.action("score", "score", "score"), Ui.action("quit", "quit", "quit"), Ui.action("help", "help", "help"), Ui.action("reset", "reset", "reset")]
} else if model.arc_status != 0 {
    [Ui.action("next", "next", "next"), Ui.action("again", "again", "again"), Ui.action("play", "play", "play"), Ui.action("challenge", "challenge", "challenge"), Ui.action("quit", "quit", "quit"), Ui.action("score", "score", "score"), Ui.action("example", "example", "example"), Ui.action("help", "help", "help"), Ui.action("reset", "reset", "reset")]
} else if model.game_round > 5 {
    [Ui.action("next", "next", "next"), Ui.action("play", "play", "play"), Ui.action("challenge", "challenge", "challenge"), Ui.action("quit", "quit", "quit"), Ui.action("score", "score", "score"), Ui.action("example", "example", "example"), Ui.action("help", "help", "help"), Ui.action("reset", "reset", "reset")]
} else {
    [Ui.action("play", "play", "play"), Ui.action("challenge", "challenge", "challenge"), Ui.action("score", "score", "score"), Ui.action("example", "example", "example"), Ui.action("help", "help", "help"), Ui.action("reset", "reset", "reset")]
}

## Campaign tier: 1 is normal, 0 is eased after a loss, 2+ is harder
## after wins. Hint/abandon debt is owed until a campaign completes.
tier_lives : U64 -> U64
tier_lives = |tier| if tier == 0 { 4 } else if tier == 1 { 3 } else { 2 }

tier_tries : U64 -> U64
tier_tries = |tier| if tier >= 3 { 2 } else { 3 }

grade_of : U64, U64 -> Str
grade_of = |score, top| if score * 10 >= top * 9 { "S" } else if score * 4 >= top * 3 { "A" } else if score * 5 >= top * 3 { "B" } else if score * 2 >= top { "C" } else if score * 10 >= top * 3 { "D" } else { "F" }

debt_cap : U64
debt_cap = 500

add_debt : Model, U64 -> Model
add_debt = |model, amount| { ..model, meta_debt: if model.meta_debt + amount > debt_cap { debt_cap } else { model.meta_debt + amount } }

stdio_view : Model -> Str
stdio_view = |model| Panel.text(panel(model))

lines : Model -> List(Str)
lines = |model| model.lines

init : U64 -> Model
init = |_seed| {
    expr: "",
    from: Unset,
    tz_mins: 0,
    lines: [],
    message: help,
    ok: Bool.True,
    presets: [],
    pinned: Bool.False,
    ws_rev: 0,
    ws_history: [],
    game_seed: 0,
    game_round: 0,
    game_score: 0,
    game_streak: 0,
    game_lives: 0,
    game_answer: 0,
    game_hint: 0,
    arc_level: 0,
    arc_score: 0,
    arc_lives: 3,
    arc_tries: 3,
    arc_status: 0,
    arc_hints: 0,
    arc_streak: 0,
    arc_pick: 1,
    meta_tier: 1,
    meta_debt: 0,
}

has_ws : Model -> Bool
has_ws = |model| model.tz_mins != 0 or !List.is_empty(model.presets) or model.pinned or model.ws_rev > 0 or !List.is_empty(model.ws_history) or model.game_seed != 0 or model.game_round != 0 or model.game_score != 0 or model.game_streak != 0 or model.game_lives != 0 or model.game_answer != 0 or model.game_hint != 0 or model.arc_status != 0 or model.arc_score != 0 or model.meta_debt != 0 or model.meta_tier != 1

push_history : List(Str), Str -> List(Str)
push_history = |hist, entry| {
    if entry == "" {
        hist
    } else {
        appended = List.append(hist, entry)
        len = List.len(appended)
        if len > max_history { List.drop_first(appended, len - max_history) } else { appended }
    }
}

bump_ws : Model, Str -> Model
bump_ws = |model, cmd| {
    ..model,
    ws_rev: if model.ws_rev < 18446744073709551615 { model.ws_rev + 1 } else { model.ws_rev },
    ws_history: push_history(model.ws_history, cmd),
}

update : Model, U64, Str -> Model
update = |model, _pid, raw| match Commands.read(raw, limit) {
    TooLong => Commands.fail(model, "Use at most 1024 bytes. Enter help for an example.")
    Multiline => Commands.fail(model, "Enter one expression at a time.")
    Help => { ..model, ok: Bool.True, message: help }
    Reset => reset_model(model)
    Example => if model.arc_status == 1 { Commands.fail(model, arcade_paused(model)) } else if model.game_round >= 1 and model.game_round <= 5 { Commands.fail(model, challenge_paused(model)) } else { apply({ ..model, from: At(1796983200) }, ["cron", "0", "9", "*", "*", "1-5"]) }
    Submit(words) => apply(model, words)
}

reset_model : Model -> Model
reset_model = |model| {
    fee = if model.arc_status == 1 or (model.game_round >= 1 and model.game_round <= 5) { 10 } else { 0 }
    base = { ..init(0), meta_tier: model.meta_tier, meta_debt: model.meta_debt }
    add_debt(base, fee)
}

lower_word : Str -> Str
lower_word = |word| Str.from_utf8_lossy(List.map(Str.to_utf8(word), |c| if c >= 65 and c <= 90 { c + 32 } else { c }))

is_valid_name : Str -> Bool
is_valid_name = |name| {
    bytes = Str.to_utf8(name)
    len = List.len(bytes)
    len >= 1 and len <= 40 and List.all(bytes, |b| (b >= 97 and b <= 122) or (b >= 65 and b <= 90) or (b >= 48 and b <= 57) or b == 45 or b == 95 or b == 46)
}

parse_tz : Str -> Try(I64, [BadTz])
parse_tz = |raw| {
    if raw == "UTC" or raw == "utc" or raw == "Z" {
        Ok(0)
    } else {
        bs = Str.to_utf8(raw)
        if List.len(bs) != 6 or at(bs, 3) != 58 {
            Err(BadTz)
        } else {
            sign = at(bs, 0)
            if sign != 43 and sign != 45 {
                Err(BadTz)
            } else {
                match (number(List.sublist(bs, { start: 1, len: 2 })), number(List.sublist(bs, { start: 4, len: 2 }))) {
                    (Ok(h), Ok(m)) if m < 60 => {
                        total = (h * 60 + m).to_i64_wrap()
                        signed = if sign == 45 { 0 - total } else { total }
                        if signed >= -720 and signed <= 840 { Ok(signed) } else { Err(BadTz) }
                    }
                    _ => Err(BadTz)
                }
            }
        }
    }
}

tz_label : I64 -> Str
tz_label = |mins| {
    if mins == 0 {
        "UTC"
    } else {
        sign = if mins < 0 { "-" } else { "+" }
        abs_m = (if mins < 0 { 0 - mins } else { mins }).to_u64_wrap()
        "UTC${sign}${pad2(abs_m / 60)}:${pad2(abs_m % 60)}"
    }
}

shift_secs : U64, I64 -> U64
shift_secs = |t, mins| {
    if mins >= 0 {
        t + mins.to_u64_wrap() * 60
    } else {
        delta = (0 - mins).to_u64_wrap() * 60
        if t >= delta { t - delta } else { 0 }
    }
}

has_preset : List(Preset), Str -> Bool
has_preset = |presets, name| List.any(presets, |p| p.name == name)

Action : [
    Ready(Model),
    Refresh({ next : Model, force_ws : Bool, ws_cmd : Str, msg_prefix : Str }),
]

apply : Model, List(Str) -> Model
apply = |model, raw_words| {
    words = List.set(raw_words, 0, lower_word(Commands.arg(raw_words, 0))) ?? raw_words
    cmd = Commands.arg(words, 0)
    bare_number = List.len(words) == 1 and (match number(Str.to_utf8(cmd)) { Ok(_) => Bool.True, Err(_) => Bool.False })
    if model.arc_status == 1 and !List.contains(["score", "quit", "+", "-", "up", "down", "enter", "guess", "hint", "help", "reset"], cmd) and !bare_number {
        Commands.fail(model, arcade_paused(model))
    } else if model.game_round >= 1 and model.game_round <= 5 and !List.contains(["1", "2", "3", "4", "answer", "guess", "hint", "next", "score", "quit", "help", "reset"], cmd) and !bare_number {
        Commands.fail(model, challenge_paused(model))
    } else if cmd == "help" and List.len(words) == 1 {
        { ..model, ok: Bool.True, message: help }
    } else if cmd == "reset" and List.len(words) == 1 {
        reset_model(model)
    } else if cmd == "example" and List.len(words) == 1 {
        apply({ ..model, from: At(1796983200) }, ["cron", "0", "9", "*", "*", "1-5"])
    } else {
    action : Action
    action = match Commands.arg(words, 0) {
        "cron" | "timer" => Refresh({ next: { ..model, expr: Str.join_with(words, " ") }, force_ws: Bool.False, ws_cmd: "", msg_prefix: "" })
        "from" => match moment(Commands.arg(words, 1)) {
            Ok(seconds) if List.len(words) == 2 => Refresh({ next: { ..model, from: At(seconds) }, force_ws: Bool.False, ws_cmd: "", msg_prefix: "" })
            _ => Ready(Commands.fail(model, "Give from a UTC time from 1970 to 9999, like from 2026-12-11T10:00 or from 2026-12-11."))
        }
        "tz" => {
            if List.len(words) != 2 {
                Ready(Commands.fail(model, "Use tz UTC, tz +05:30 or tz -08:00 (range -12:00 to +14:00)."))
            } else {
                match parse_tz(Commands.arg(words, 1)) {
                    Err(_) => Ready(Commands.fail(model, "Give tz as UTC, +HH:MM or -HH:MM between -12:00 and +14:00."))
                    Ok(mins) => Refresh({ next: { ..model, tz_mins: mins }, force_ws: Bool.True, ws_cmd: "tz ${Commands.arg(words, 1)}", msg_prefix: "" })
                }
            }
        }
        "save" => {
            pname = Commands.arg(words, 1)
            if List.len(words) != 2 or !is_valid_name(pname) {
                Ready(Commands.fail(model, "Use save <name> with 1 to 40 letters, digits, -, _ or .."))
            } else if model.expr == "" {
                Ready(Commands.fail(model, "Enter a cron or timer expression before saving."))
            } else if !has_preset(model.presets, pname) and List.len(model.presets) >= max_presets {
                Ready(Commands.fail(model, "At most 16 schedules can be saved. Use unsave <name> first."))
            } else {
                presets = if has_preset(model.presets, pname) {
                    List.map(model.presets, |p| if p.name == pname { { name: pname, command: model.expr } } else { p })
                } else {
                    List.append(model.presets, { name: pname, command: model.expr })
                }
                Ready(bump_ws({ ..model, presets, ok: Bool.True, message: "Saved schedule '${pname}'." }, "save ${pname}"))
            }
        }
        "schedules" | "presets" => {
            if List.len(words) != 1 {
                Ready(Commands.fail(model, "Enter schedules or presets on its own."))
            } else if List.is_empty(model.presets) {
                Ready({ ..model, lines: ["No saved schedules."], ok: Bool.True, message: "No saved schedules yet. Use save <name>." })
            } else {
                rows = List.map(model.presets, |p| "${p.name}: ${p.command}")
                Ready({ ..model, lines: rows, ok: Bool.True, message: "Listing ${List.len(model.presets).to_str()} saved schedule(s)." })
            }
        }
        "load" => {
            pname = Commands.arg(words, 1)
            if List.len(words) != 2 {
                Ready(Commands.fail(model, "Use load <name> to load a saved schedule."))
            } else {
                match List.find_first(model.presets, |p| p.name == pname) {
                    Err(_) => Ready(Commands.fail(model, "No saved schedule named '${pname}'."))
                    Ok(found) => Refresh({ next: { ..model, expr: found.command }, force_ws: Bool.True, ws_cmd: "load ${pname}", msg_prefix: "Loaded schedule '${pname}': " })
                }
            }
        }
        "unsave" => {
            pname = Commands.arg(words, 1)
            if List.len(words) != 2 {
                Ready(Commands.fail(model, "Use unsave <name> to remove a saved schedule."))
            } else if !has_preset(model.presets, pname) {
                Ready(Commands.fail(model, "No saved schedule named '${pname}'."))
            } else {
                next_presets = List.keep_if(model.presets, |p| p.name != pname)
                Ready(bump_ws({ ..model, presets: next_presets, ok: Bool.True, message: "Removed schedule '${pname}'." }, "unsave ${pname}"))
            }
        }
        "overlaps" => Ready(run_overlaps(model, words))
        "history" => {
            if List.len(words) != 1 {
                Ready(Commands.fail(model, "Enter history on its own."))
            } else {
                hist = effective_history(model)
                if List.is_empty(hist) {
                    Ready({ ..model, lines: ["No command history yet."], ok: Bool.True, message: "No commands recorded yet." })
                } else {
                    rows = List.map_with_index(hist, |entry, i| "${(i + 1).to_str()}. ${entry}")
                    Ready({ ..model, lines: rows, ok: Bool.True, message: "Showing ${List.len(hist).to_str()} history entries." })
                }
            }
        }
        "pin" => Ready(if List.len(words) == 1 { bump_ws({ ..model, pinned: Bool.True, ok: Bool.True, message: "Workspace pinned for permanent backup." }, "pin") } else { Commands.fail(model, "Enter pin on its own.") })
        "unpin" => Ready(if List.len(words) == 1 { bump_ws({ ..model, pinned: Bool.False, ok: Bool.True, message: "Workspace unpinned (auto_saved)." }, "unpin") } else { Commands.fail(model, "Enter unpin on its own.") })
        "play" | "again" | "score" | "quit" | "+" | "-" | "up" | "down" | "enter" => Ready(apply_arcade(model, words))
        "guess" | "hint" => Ready(if model.arc_status != 0 { apply_arcade(model, words) } else { apply_challenge(model, words) })
        "next" => Ready(if model.arc_status != 0 or model.game_round == 0 { apply_arcade(model, words) } else { apply_challenge(model, words) })
        "answer" => Ready(if model.arc_status == 1 { apply_arcade(model, words) } else { apply_challenge(model, words) })
        "challenge" | "quiz" | "restart" | "1" | "2" | "3" | "4" => Ready(apply_challenge(model, words))
        _ => Ready(if model.arc_status == 1 and List.len(words) == 1 {
            match number(Str.to_utf8(Commands.arg(words, 0))) {
                Ok(n) => arcade_guess(model, n)
                Err(_) => Commands.fail(model, arcade_paused(model))
            }
        } else if model.game_round >= 1 and model.game_round <= 5 and List.len(words) == 1 {
            apply_challenge(model, words)
        } else {
            Commands.fail(model, "ERROR: unknown command '${cmd}'. Nothing changed. ${buttons_row(model)} Enter help for the explainer commands.")
        })
    }
    match action {
        Ready(m) => m
        Refresh(r) => show(r.next, model, r.force_ws, r.ws_cmd, r.msg_prefix)
    }
    }
}

# --- Challenge quiz (additive arcade mode) ---
# Five escalating rounds, goal 300, three lives. Odd rounds ask what an
# expression means (describe), even rounds its next run (upcoming/stamp)
# after a fixed moment. Correct +100, hint -25, wrong/skip -1 life.
# game_round 0 = inactive, 1-5 = playing, 6 = over; game_answer 0 = answered.

game_goal : I64
game_goal = 300

challenge_base : U64
challenge_base = 1796983200

challenge_pool : List(Str)
challenge_pool = ["cron 0 9 * * *", "cron 30 8 * * *", "cron 0 9 * * 1-5", "cron */15 * * * *", "cron 0 0 13 * 5", "cron 30 2 1 * *", "cron 0 8-18 * * 1-5", "timer Fri *-*-13 00:00", "cron 0 0 29 2 *", "cron 15 3 1 jan-mar *"]

challenge_index : U64, U64 -> U64
challenge_index = |seed, round| (round - 1) * 2 + seed % 2

challenge_expr : U64, U64 -> Str
challenge_expr = |seed, round| List.get(challenge_pool, challenge_index(seed, round)) ?? "cron 0 9 * * *"

challenge_answer_for : U64, U64 -> U64
challenge_answer_for = |seed, round| {
    k = (seed + round) % 4
    if k == 0 { 1 } else { 5 - k }
}

challenge_describe : Str -> Str
challenge_describe = |expr| match parse_spec_expr(expr) {
    Ok(spec) => describe(spec)
    Err(_) => expr
}

challenge_next_time : Str -> U64
challenge_next_time = |expr| match parse_spec_expr(expr) {
    Ok(spec) => List.first(upcoming(spec, challenge_base, 1)) ?? challenge_base
    Err(_) => challenge_base
}

challenge_options : Model -> List(Str)
challenge_options = |model| {
    expr = challenge_expr(model.game_seed, model.game_round)
    idx = challenge_index(model.game_seed, model.game_round)
    base_opts = if model.game_round % 2 == 0 {
        t = challenge_next_time(expr)
        secs = Str.starts_with(expr, "timer ")
        [stamp(t, secs), stamp(t + 3600, secs), stamp(t + 86400, secs), stamp(t + 604800, secs)]
    } else {
        [challenge_describe(expr), challenge_describe(List.get(challenge_pool, (idx + 2) % 10) ?? expr), challenge_describe(List.get(challenge_pool, (idx + 4) % 10) ?? expr), challenge_describe(List.get(challenge_pool, (idx + 6) % 10) ?? expr)]
    }
    k = (model.game_seed + model.game_round) % 4
    List.concat(List.drop_first(base_opts, k), List.take_first(base_opts, k))
}

challenge_status : Model -> Str
challenge_status = |model| {
    level = if model.game_round > 5 { 5 } else if model.game_round == 0 { 1 } else { model.game_round }
    danger = if model.game_lives >= 3 { "Low" } else if model.game_lives == 2 { "Medium" } else if model.game_lives == 1 { "High!" } else { "Out" }
    "SCORE: ${model.game_score.to_str()}  GOAL: ${game_goal.to_str()}  Streak: ${model.game_streak.to_str()}  Level: ${level.to_str()}  Lives: ${model.game_lives.to_str()}  Tier: ${model.meta_tier.to_str()}  Debt: ${model.meta_debt.to_str()}  DANGER: ${danger}"
}

challenge_paused : Model -> Str
challenge_paused = |model| "ERROR: the explainer is paused during quiz round ${model.game_round.to_str()}/5 - answer, hint, next, or quit first. Nothing changed. ${buttons_row(model)}"

challenge_grade : Model -> Str
challenge_grade = |model| if model.game_lives == 0 { "F" } else { grade_of(if model.game_score > 0 { model.game_score.to_u64_wrap() } else { 0 }, 500) }

challenge_verdict : Model -> Str
challenge_verdict = |model| if model.game_lives == 0 { "Game over — out of lives." } else if model.game_score >= game_goal { "You win!" } else { "Game over — goal missed." }

challenge_hint_text : Model, U64 -> Str
challenge_hint_text = |model, which| {
    if which == 2 {
        "Hint: option ${(challenge_answer_for(model.game_seed, model.game_round) % 4 + 1).to_str()} is wrong."
    } else {
        expr = challenge_expr(model.game_seed, model.game_round)
        words = Str.split_on(expr, " ")
        if Str.starts_with(expr, "cron ") and List.len(words) == 6 {
            "Hint: minute=${Commands.arg(words, 1)} hour=${Commands.arg(words, 2)} day-of-month=${Commands.arg(words, 3)} month=${Commands.arg(words, 4)} day-of-week=${Commands.arg(words, 5)}."
        } else {
            "Hint: read it as weekdays, then date, then time: ${Str.join_with(List.drop_first(words, 1), " ")}."
        }
    }
}

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    if model.game_round > 5 {
        [challenge_verdict(model), "GRADE: ${challenge_grade(model)}  Tier: ${model.meta_tier.to_str()}  Debt: ${model.meta_debt.to_str()}", challenge_status(model), "Enter challenge to restart, or next for a new seed.", buttons_row(model)]
    } else if model.game_round == 0 {
        ["GOAL: score ${game_goal.to_str()} in 5 quiz rounds.", "SCORE: 0  DANGER: Low  Tier: ${model.meta_tier.to_str()}  Debt: ${model.meta_debt.to_str()}", "Enter challenge to start the quiz.", buttons_row(model)]
    } else {
        expr = challenge_expr(model.game_seed, model.game_round)
        question = if model.game_round % 2 == 0 {
            "After ${stamp(challenge_base, Bool.False)} UTC, when does ${expr} next run?"
        } else {
            "What does ${expr} mean?"
        }
        hints = if model.game_hint >= 2 {
            [challenge_hint_text(model, 1), challenge_hint_text(model, 2)]
        } else if model.game_hint == 1 {
            [challenge_hint_text(model, 1)]
        } else {
            []
        }
        head = ["GOAL round ${model.game_round.to_str()}/5: score ${game_goal.to_str()} by the end.", challenge_status(model), question]
        opts = List.map_with_index(challenge_options(model), |opt, i| "${(i + 1).to_str()}) ${opt}")
        List.concat(List.concat(head, opts), List.append(hints, buttons_row(model)))
    }
}

challenge_view : Model, Str, Bool -> Model
challenge_view = |model, message, ok| { ..model, ok, lines: challenge_lines(model), message }

challenge_start : Model, U64 -> Model
challenge_start = |model, seed| {
    base = { ..model, game_seed: seed, game_round: 1, game_score: 0 - model.meta_debt.to_i64_wrap(), game_streak: 0, game_lives: tier_lives(model.meta_tier), game_answer: challenge_answer_for(seed, 1), game_hint: 0, arc_level: 0, arc_score: 0, arc_lives: 3, arc_tries: 3, arc_status: 0, arc_hints: 0, arc_streak: 0, arc_pick: 1 }
    challenge_view(base, "Challenge started: 5 rounds, goal ${game_goal.to_str()}, ${base.game_lives.to_str()} lives, tier ${model.meta_tier.to_str()}, starting score ${base.game_score.to_str()} (debt ${model.meta_debt.to_str()}). Answer 1-4, hint costs 25 plus 25 debt, next skips (-1 life).", Bool.True)
}

## Move to the next round, or end the game after round 5 / at 0 lives.
challenge_advance : Model, Str, Bool -> Model
challenge_advance = |model, message, ok| {
    if model.game_round >= 5 or model.game_lives == 0 {
        won_game = model.game_lives > 0 and model.game_score >= game_goal
        tier = if won_game { if model.meta_tier >= 5 { 5 } else { model.meta_tier + 1 } } else if model.meta_tier > 0 { model.meta_tier - 1 } else { 0 }
        ended = { ..model, game_round: 6, game_answer: 0, meta_tier: tier, meta_debt: 0 }
        challenge_view(ended, "${message} ${challenge_verdict(ended)} GRADE: ${challenge_grade(model)}. Tier now ${tier.to_str()} (${if won_game { "harder next" } else { "eased next" }}), debt cleared. Enter challenge to restart, or next for a new seed.", ok)
    } else {
        nxt = { ..model, game_round: model.game_round + 1, game_hint: 0, game_answer: challenge_answer_for(model.game_seed, model.game_round + 1) }
        challenge_view(nxt, message, ok)
    }
}

apply_challenge : Model, List(Str) -> Model
apply_challenge = |model, words| match Commands.arg(words, 0) {
    "challenge" | "quiz" | "restart" => {
        if model.game_round >= 1 and model.game_round <= 5 {
            Commands.fail(model, challenge_paused(model))
        } else if Commands.arg(words, 0) == "restart" and model.game_round == 0 and model.arc_status == 0 {
            Commands.fail(model, "ERROR: nothing to restart. Nothing changed. ${buttons_row(model)}")
        } else if List.len(words) == 1 {
            challenge_start(model, if model.game_seed == 0 { 1 } else { model.game_seed })
        } else if List.len(words) == 2 {
            match number(Str.to_utf8(Commands.arg(words, 1))) {
                Ok(seed) if seed >= 1 and seed <= 999999 => challenge_start(model, seed)
                _ => Commands.fail(model, "ERROR: use challenge or challenge <seed> with a seed from 1 to 999999. Nothing changed.")
            }
        } else {
            Commands.fail(model, "ERROR: use challenge or challenge <seed>. Nothing changed.")
        }
    }
    "hint" => {
        if List.len(words) != 1 {
            Commands.fail(model, "ERROR: enter hint on its own. Nothing changed.")
        } else if model.game_round == 0 {
            Commands.fail(model, "ERROR: enter challenge first, then hint. Nothing changed. ${buttons_row(model)}")
        } else if model.game_round > 5 {
            Commands.fail(model, "ERROR: game over. Enter challenge to restart or next for a new seed. Nothing changed. ${buttons_row(model)}")
        } else if model.game_answer == 0 {
            Commands.fail(model, "ERROR: already answered. Enter next for the next round. Nothing changed. ${buttons_row(model)}")
        } else if model.game_hint >= 2 {
            Commands.fail(model, "ERROR: no more hints this round (cap 2). Nothing changed.")
        } else {
            hinted = add_debt({ ..model, game_score: model.game_score - 25, game_hint: model.game_hint + 1 }, 25)
            challenge_view(hinted, "Hint used: -25 points, +25 debt (debt ${hinted.meta_debt.to_str()} survives quit/reset/restore).", Bool.True)
        }
    }
    "next" => {
        if List.len(words) != 1 {
            Commands.fail(model, "ERROR: enter next on its own. Nothing changed.")
        } else if model.game_round == 0 {
            Commands.fail(model, "ERROR: next is only earned after answering, or after a finished quiz. Nothing changed. ${buttons_row(model)}")
        } else if model.game_round > 5 {
            challenge_start(model, if model.game_seed >= 999999 { 1 } else { model.game_seed + 1 })
        } else if model.game_answer != 0 {
            skipped = { ..model, game_lives: if model.game_lives > 0 { model.game_lives - 1 } else { 0 }, game_streak: 0, game_answer: 0 }
            challenge_advance(skipped, "Skipped (-1 life). The correct option is not revealed.", Bool.False)
        } else {
            challenge_advance(model, "Round ${(model.game_round + 1).to_str()} of 5.", Bool.True)
        }
    }
    _ => {
        verb = Commands.arg(words, 0)
        guess_raw = if List.len(words) == 1 { verb } else { Commands.arg(words, 1) }
        guess = match number(Str.to_utf8(guess_raw)) {
            Ok(n) if n >= 1 and n <= 4 and ((List.len(words) == 1 and verb != "answer" and verb != "guess") or (List.len(words) == 2 and (verb == "answer" or verb == "guess"))) => Ok(n)
            _ => Err(Invalid)
        }
        match guess {
            Err(_) => Commands.fail(model, "ERROR: answer with answer <1-4>, guess <1-4>, or just 1, 2, 3 or 4. Nothing changed. ${buttons_row(model)}")
            Ok(n) => {
                if model.game_round == 0 {
                    Commands.fail(model, "ERROR: enter challenge first, then answer 1-4. Nothing changed. ${buttons_row(model)}")
                } else if model.game_round > 5 {
                    Commands.fail(model, "ERROR: game over. Enter challenge to restart or next for a new seed. Nothing changed. ${buttons_row(model)}")
                } else if model.game_answer == 0 {
                    Commands.fail(model, "ERROR: already answered. Enter next for the next round. Nothing changed. ${buttons_row(model)}")
                } else if n == model.game_answer {
                    scored = { ..model, game_score: model.game_score + 100, game_streak: model.game_streak + 1, game_answer: 0 }
                    if model.game_round >= 5 {
                        challenge_advance(scored, "Correct! +100 points.", Bool.True)
                    } else {
                        viewed = challenge_view(scored, "Correct! +100 points. Enter next.", Bool.True)
                        { ..viewed, lines: List.append(challenge_lines(scored), "Correct! +100 points. Enter next.") }
                    }
                } else {
                    hurt = { ..model, game_lives: if model.game_lives > 0 { model.game_lives - 1 } else { 0 }, game_streak: 0, game_answer: 0 }
                    note = "Wrong (-1 life). The correct option is not revealed."
                    if model.game_round >= 5 or hurt.game_lives == 0 {
                        challenge_advance(hurt, note, Bool.False)
                    } else {
                        viewed = challenge_view(hurt, "${note} Enter next.", Bool.False)
                        { ..viewed, lines: List.append(challenge_lines(hurt), "${note} Enter next.") }
                    }
                }
            }
        }
    }
}

# --- Arcade challenge (play): 8 escalating numeric rounds ---
# Exact whole-number answers from the cron domain: runs per hour/week/day,
# an inclusive hour range, a weekday total, a next-run hour after a Friday,
# cron's either-or day rule in a named month, and a per-day step total.
# Status: 0 idle, 1 playing, 2 won, 3 lost. Three tries a round, three
# lives a campaign; a failed round repeats at the cost of a life. Hints
# shave 15 off the award, streaks raise it. The explainer (and the quiz)
# pause while a round is live; quit leaves, next/again restart after the
# end. Starting play clears any quiz, and starting the quiz clears this.

arcade_prompt : U64 -> Str
arcade_prompt = |level| if level == 1 { "cron */15 * * * * - how many runs in one hour?" } else if level == 2 { "cron 0 9 * * 1-5 - how many runs in one week?" } else if level == 3 { "cron 0 */3 * * * - how many runs in one day?" } else if level == 4 { "cron 30 8-18 * * * - how many runs in one day?" } else if level == 5 { "cron */20 9-17 * * 1-5 - how many runs on one weekday?" } else if level == 6 { "After Fri 2026-12-11 10:00 UTC, cron 30 8 * * 1-5 next runs at what hour (0-23)?" } else if level == 7 { "cron 0 0 13 * 5 - how many runs in December 2026?" } else if level == 8 { "cron */12 * * * * - how many runs in one day?" } else { "No round." }

arcade_answer : U64 -> U64
arcade_answer = |level| if level == 1 { 4 } else if level == 2 { 5 } else if level == 3 { 8 } else if level == 4 { 11 } else if level == 5 { 27 } else if level == 6 { 8 } else if level == 7 { 5 } else if level == 8 { 120 } else { 0 }

arcade_hint : U64 -> Str
arcade_hint = |level| if level == 1 { "Minutes 0, 15, 30 and 45 - count them." } else if level == 2 { "Once a day, Monday to Friday." } else if level == 3 { "Hours 0, 3, 6, ... up to 21." } else if level == 4 { "The hour range 8-18 includes both ends." } else if level == 5 { "Three runs an hour across nine hours, 9 to 17 inclusive." } else if level == 6 { "Friday 08:30 has passed; the weekend is skipped." } else if level == 7 { "Cron runs on the 13th or on a Friday - count December Fridays, then add the 13th if it is not one." } else if level == 8 { "Five runs an hour, twenty-four hours." } else { "No hint." }

arcade_paused : Model -> Str
arcade_paused = |model| "ERROR: the explainer is paused during arcade round ${model.arc_level.to_str()}/8 - guess, hint, or quit first. Nothing changed. ${buttons_row(model)}"

arcade_grade : Model -> Str
arcade_grade = |model| if model.arc_status == 2 { grade_of(model.arc_score, 2020) } else if model.arc_status == 3 { "F" } else { grade_of(model.arc_score, 2020) }

arcade_score_text : Model -> Str
arcade_score_text = |model| if model.arc_status == 1 {
    "SCORE: ${model.arc_score.to_str()}  GOAL: clear round 8  Round: ${model.arc_level.to_str()}/8  Lives: ${model.arc_lives.to_str()}  Tries: ${model.arc_tries.to_str()}  Streak: ${model.arc_streak.to_str()}  Pick: ${model.arc_pick.to_str()}  Tier: ${model.meta_tier.to_str()}  Debt: ${model.meta_debt.to_str()}  DANGER: ${if model.arc_lives == 1 or model.arc_tries == 1 { "High!" } else if model.arc_lives == 2 or model.arc_tries == 2 { "Medium" } else { "Low" }}"
} else if model.arc_status == 2 {
    "YOU WIN! Final score: ${model.arc_score.to_str()}. GRADE: ${arcade_grade(model)}  Tier: ${model.meta_tier.to_str()}  Debt: ${model.meta_debt.to_str()}  DANGER: Low. Type next to play again."
} else if model.arc_status == 3 {
    "GAME OVER. Final score: ${model.arc_score.to_str()}. GRADE: F  Tier: ${model.meta_tier.to_str()}  Debt: ${model.meta_debt.to_str()}  DANGER: Out. Type next to retry."
} else if model.game_round != 0 {
    challenge_status(model)
} else {
    "SCORE: 0  GOAL: clear 8 arcade rounds or score ${game_goal.to_str()} in the quiz  Tier: ${model.meta_tier.to_str()}  Debt: ${model.meta_debt.to_str()}  DANGER: Low. No game running. Type play or challenge to start."
}

arcade_lines : Model -> List(Str)
arcade_lines = |model| if model.arc_status == 1 {
    danger = if model.arc_lives == 1 or model.arc_tries == 1 { ["DANGER: last ${if model.arc_lives == 1 { "life" } else { "try" }} - a wrong guess costs ${if model.arc_tries == 1 { "a life" } else { "a try" }}!"] } else { [] }
    List.concat(["GOAL round ${model.arc_level.to_str()}/8: ${arcade_prompt(model.arc_level)}", arcade_score_text(model), "Guess with guess <n> or a bare number; + / - moves the pick by 1, up/down by 10, guess/enter commits it. One hint a round, 15 debt; quit leaves (+10 abandon debt).", buttons_row(model)], danger)
} else if model.arc_status == 0 and model.game_round >= 1 and model.game_round <= 5 {
    challenge_lines(model)
} else if model.arc_status == 0 and model.game_round > 5 {
    challenge_lines(model)
} else if model.arc_status == 0 {
    ["GOAL: clear 8 arcade rounds, or score ${game_goal.to_str()} in the 5-round quiz.", arcade_score_text(model), "Arcade challenge: type play for 8 rounds guessing exact run counts and next-run hours.", buttons_row(model)]
} else {
    [arcade_score_text(model), "GRADE: ${arcade_grade(model)}  Tier: ${model.meta_tier.to_str()} (${if model.arc_status == 2 { "harder next" } else { "eased next" }})", "Type next or again to play again, or quit to leave.", buttons_row(model)]
}

arcade_view : Model, Str, Bool -> Model
arcade_view = |model, message, ok| { ..model, ok, lines: arcade_lines(model), message }

arcade_start : Model -> Model
arcade_start = |model| {
    base = { ..model, game_seed: 0, game_round: 0, game_score: 0, game_streak: 0, game_lives: 0, game_answer: 0, game_hint: 0, arc_level: 1, arc_score: 0, arc_lives: tier_lives(model.meta_tier), arc_tries: tier_tries(model.meta_tier), arc_status: 1, arc_hints: 0, arc_streak: 0, arc_pick: 1 }
    arcade_view(base, "Arcade challenge: 8 rounds, ${base.arc_tries.to_str()} tries a round, ${base.arc_lives.to_str()} lives, tier ${model.meta_tier.to_str()}, debt ${model.meta_debt.to_str()} owed at the end. Round 1/8: ${arcade_prompt(1)} Guess the exact whole number.", Bool.True)
}

arcade_quit : Model -> Model
arcade_quit = |model| if model.arc_status == 0 and model.game_round >= 1 and model.game_round <= 5 {
    left_q = add_debt({ ..model, game_seed: 0, game_round: 0, game_score: 0, game_streak: 0, game_lives: 0, game_answer: 0, game_hint: 0 }, 10)
    { ..left_q, ok: Bool.True, lines: arcade_lines(left_q), message: "Left the quiz at round ${model.game_round.to_str()}/5 (+10 abandon debt, debt ${left_q.meta_debt.to_str()} survives quit/reset/restore). Type challenge to start again, or use the explainer." }
} else if model.arc_status == 0 and model.game_round > 5 {
    left_q = { ..model, game_seed: 0, game_round: 0, game_score: 0, game_streak: 0, game_lives: 0, game_answer: 0, game_hint: 0 }
    { ..left_q, ok: Bool.True, lines: arcade_lines(left_q), message: "Left the finished quiz. Type play or challenge to start again, or use the explainer." }
} else if model.arc_status == 0 {
    Commands.fail(model, "ERROR: no game running. Nothing changed. ${buttons_row(model)}")
} else {
    fee = if model.arc_status == 1 { 10 } else { 0 }
    left = add_debt({ ..model, arc_level: 0, arc_score: 0, arc_lives: 3, arc_tries: 3, arc_status: 0, arc_hints: 0, arc_streak: 0, arc_pick: 1 }, fee)
    arcade_view(left, "Left the arcade challenge at round ${model.arc_level.to_str()}/8 with score ${model.arc_score.to_str()}${if fee > 0 { " (+10 abandon debt, debt ${left.meta_debt.to_str()} survives quit/reset/restore)" } else { "" }}. Type play to start again, or use the explainer.", Bool.True)
}

arcade_adjust : Model, U64, Bool -> Model
arcade_adjust = |model, step, up| if model.arc_status != 1 {
    Commands.fail(model, "ERROR: no round live. Nothing changed. ${buttons_row(model)}")
} else {
    raw_pick = if up { model.arc_pick + step } else if model.arc_pick > step { model.arc_pick - step } else { 1 }
    pick = if raw_pick > 999999 { 999999 } else { raw_pick }
    arcade_view({ ..model, arc_pick: pick }, "Pick: ${pick.to_str()}. Type guess to commit it, or + / - / up / down to move it.", Bool.True)
}

arcade_guess : Model, U64 -> Model
arcade_guess = |model, guess| {
    if model.arc_status != 1 {
        Commands.fail(model, "ERROR: no round live. Nothing changed. ${buttons_row(model)}")
    } else if guess == 0 or guess > 999999 {
        Commands.fail(model, "ERROR: guess a whole number from 1 to 999999. Nothing changed - no try spent.")
    } else if guess == arcade_answer(model.arc_level) {
        paid = 60 + 20 * model.arc_tries + 10 * model.arc_level + 25 * model.arc_streak
        gross = model.arc_score + paid
        if model.arc_level >= 8 {
            score = if gross > model.meta_debt { gross - model.meta_debt } else { 0 }
            tier = if model.meta_tier >= 5 { 5 } else { model.meta_tier + 1 }
            won = { ..model, arc_score: score, arc_status: 2, arc_streak: model.arc_streak + 1, meta_tier: tier, meta_debt: 0 }
            arcade_view(won, "Correct! +${paid.to_str()} points${if model.meta_debt > 0 { ", -${model.meta_debt.to_str()} debt paid" } else { "" }}. YOU WIN! Final score: ${score.to_str()}. GRADE: ${arcade_grade(won)}. Tier now ${tier.to_str()} (harder next). Type next to play again.", Bool.True)
        } else {
            nxt = { ..model, arc_level: model.arc_level + 1, arc_score: gross, arc_tries: tier_tries(model.meta_tier), arc_hints: 0, arc_streak: model.arc_streak + 1, arc_pick: 1 }
            arcade_view(nxt, "Correct! +${paid.to_str()} points. Round ${nxt.arc_level.to_str()}/8: ${arcade_prompt(nxt.arc_level)}", Bool.True)
        }
    } else {
        answer = arcade_answer(model.arc_level)
        gap = if guess > answer { guess - answer } else { answer - guess }
        near = if gap <= 2 or gap * 10 <= answer { "Close! " } else { "" }
        direction = if guess < answer { "too low" } else { "too high" }
        if model.arc_tries > 1 {
            tries = model.arc_tries - 1
            arcade_view({ ..model, arc_tries: tries, arc_pick: guess }, "${near}${guess.to_str()} is ${direction}. ${tries.to_str()} tries left this round.", Bool.True)
        } else if model.arc_lives > 1 {
            lives = model.arc_lives - 1
            arcade_view({ ..model, arc_lives: lives, arc_tries: tier_tries(model.meta_tier), arc_streak: 0, arc_pick: 1 }, "${near}${guess.to_str()} is ${direction} - round failed, the answer is not revealed. ${lives.to_str()} lives left; same round again: ${arcade_prompt(model.arc_level)}", Bool.True)
        } else {
            score = if model.arc_score > model.meta_debt { model.arc_score - model.meta_debt } else { 0 }
            tier = if model.meta_tier > 0 { model.meta_tier - 1 } else { 0 }
            lost = { ..model, arc_score: score, arc_lives: 0, arc_tries: 0, arc_status: 3, arc_streak: 0, meta_tier: tier, meta_debt: 0 }
            arcade_view(lost, "${near}${guess.to_str()} is ${direction} - the answer is not revealed. GAME OVER. Final score: ${score.to_str()}. GRADE: F. Tier now ${tier.to_str()} (eased next). Type next to retry.", Bool.False)
        }
    }
}

apply_arcade : Model, List(Str) -> Model
apply_arcade = |model, words| match Commands.arg(words, 0) {
    "play" => if List.len(words) != 1 { Commands.fail(model, "ERROR: enter play on its own. Nothing changed.") } else if model.arc_status == 1 { Commands.fail(model, arcade_paused(model)) } else if model.game_round >= 1 and model.game_round <= 5 { Commands.fail(model, challenge_paused(model)) } else { arcade_start(model) }
    "again" => if List.len(words) != 1 { Commands.fail(model, "ERROR: enter again on its own. Nothing changed.") } else if model.arc_status == 2 or model.arc_status == 3 { arcade_start(model) } else { Commands.fail(model, "ERROR: again is only earned after a finished arcade campaign. Nothing changed. ${buttons_row(model)}") }
    "next" => if List.len(words) != 1 { Commands.fail(model, "ERROR: enter next on its own. Nothing changed.") } else if model.arc_status == 2 or model.arc_status == 3 { arcade_start(model) } else { Commands.fail(model, "ERROR: next is only earned after a finished campaign (or an answered quiz round). Nothing changed. ${buttons_row(model)}") }
    "hint" => if List.len(words) != 1 {
        Commands.fail(model, "ERROR: enter hint on its own. Nothing changed.")
    } else if model.arc_status != 1 {
        Commands.fail(model, "ERROR: no round live. Nothing changed. ${buttons_row(model)}")
    } else if model.arc_hints >= 1 {
        Commands.fail(model, "ERROR: one hint a round (cap reached). Nothing changed.")
    } else {
        hinted = add_debt({ ..model, arc_hints: model.arc_hints + 1 }, 15)
        arcade_view(hinted, "Hint (15 debt, debt ${hinted.meta_debt.to_str()} survives quit/reset/restore): ${arcade_hint(model.arc_level)}", Bool.True)
    }
    "score" => if List.len(words) != 1 { Commands.fail(model, "ERROR: enter score on its own. Nothing changed.") } else if model.arc_status == 0 and !(model.game_round >= 1 and model.game_round <= 5) { { ..model, ok: Bool.True, message: arcade_score_text(model) } } else { arcade_view(model, arcade_score_text(model), Bool.True) }
    "quit" => if List.len(words) == 1 { arcade_quit(model) } else { Commands.fail(model, "ERROR: enter quit on its own. Nothing changed.") }
    "+" => if List.len(words) == 1 { arcade_adjust(model, 1, Bool.True) } else { Commands.fail(model, "ERROR: enter + on its own. Nothing changed.") }
    "up" => if List.len(words) == 1 { arcade_adjust(model, 10, Bool.True) } else { Commands.fail(model, "ERROR: enter up on its own. Nothing changed.") }
    "-" => if List.len(words) == 1 { arcade_adjust(model, 1, Bool.False) } else { Commands.fail(model, "ERROR: enter - on its own. Nothing changed.") }
    "down" => if List.len(words) == 1 { arcade_adjust(model, 10, Bool.False) } else { Commands.fail(model, "ERROR: enter down on its own. Nothing changed.") }
    "enter" => if List.len(words) == 1 { arcade_guess(model, model.arc_pick) } else { Commands.fail(model, "ERROR: enter enter on its own. Nothing changed.") }
    _ => {
        if List.len(words) == 1 and Commands.arg(words, 0) == "guess" {
            arcade_guess(model, model.arc_pick)
        } else if List.len(words) == 2 and Commands.arg(words, 0) == "guess" {
            match number(Str.to_utf8(Commands.arg(words, 1))) {
                Ok(n) => arcade_guess(model, n)
                Err(_) => Commands.fail(model, "ERROR: guess the exact whole number with guess <n>, a bare number, or + / - then guess. Nothing changed - no try spent.")
            }
        } else {
            Commands.fail(model, "ERROR: guess the exact whole number with guess <n>, a bare number, or + / - then guess. Nothing changed - no try spent. ${buttons_row(model)}")
        }
    }
}

parse_spec_expr : Str -> Try(Spec, Str)
parse_spec_expr = |expr| {
    words = Str.split_on(expr, " ")
    kind = Commands.arg(words, 0)
    rest = List.drop_first(words, 1)
    if kind == "cron" { cron(rest) } else { timer(rest) }
}

overlaps_loop : List(Preset), U64, U64, U64, List({ name : Str, times : List(U64) }) -> List({ name : Str, times : List(U64) })
overlaps_loop = |presets, start, end, idx, acc| match List.get(presets, idx) {
    Err(_) => acc
    Ok(p) => {
        next = match parse_spec_expr(p.command) {
            Ok(spec) => List.append(acc, { name: p.name, times: List.keep_if(upcoming(spec, start, 64), |t| t <= end) })
            Err(_) => acc
        }
        overlaps_loop(presets, start, end, idx + 1, next)
    }
}

run_overlaps : Model, List(Str) -> Model
run_overlaps = |model, words| {
    if List.len(words) != 3 {
        Commands.fail(model, "Use overlaps <from-time> <hours> where hours is 1..168, e.g. overlaps 2026-12-14T00:00 24.")
    } else if List.len(model.presets) < 2 {
        Commands.fail(model, "Save at least 2 schedules with save <name> before running overlaps.")
    } else {
        hrs_raw = Commands.arg(words, 2)
        hrs_parsed = if Str.count_utf8_bytes(hrs_raw) <= 3 { number(Str.to_utf8(hrs_raw)) } else { Err(Invalid) }
        match (moment(Commands.arg(words, 1)), hrs_parsed) {
            (Ok(start), Ok(hours)) if hours >= 1 and hours <= 168 => {
                entries = overlaps_loop(model.presets, start, start + hours * 3600, 0, [])
                all_times = List.fold(entries, [], |acc, e| List.fold(e.times, acc, |ts, v| if List.contains(ts, v) { ts } else { List.append(ts, v) }))
                collisions = List.fold(all_times, [], |acc, t| {
                    matching = List.fold(entries, [], |names, e| if List.contains(e.times, t) { List.append(names, e.name) } else { names })
                    if List.len(matching) >= 2 {
                        lbl = if model.tz_mins == 0 {
                            "${stamp(t, Bool.False)} UTC"
                        } else {
                            "${stamp(shift_secs(t, model.tz_mins), Bool.False)} ${tz_label(model.tz_mins)} (UTC ${stamp(t, Bool.False)})"
                        }
                        List.append(acc, "Overlap at ${lbl}: ${Str.join_with(matching, ", ")}")
                    } else {
                        acc
                    }
                })
                hdr = "Overlaps across ${List.len(entries).to_str()} schedules (${hours.to_str()}h from ${stamp(start, Bool.False)} UTC):"
                out = if List.is_empty(collisions) {
                    [hdr, "No overlapping run times in this ${hours.to_str()}h window."]
                } else {
                    List.prepend(List.take_first(collisions, 32), hdr)
                }
                bump_ws({ ..model, lines: out, ok: Bool.True, message: "Found ${List.len(collisions).to_str()} overlap(s) in ${hours.to_str()}h window." }, Str.join_with(words, " "))
            }
            _ => Commands.fail(model, "Give overlaps a valid UTC start time and hours from 1 to 168.")
        }
    }
}

## Explain `next.expr` from `next.from`, or keep `before` and say why not.
show : Model, Model, Bool, Str, Str -> Model
show = |next, before, force_ws, ws_cmd, msg_prefix| {
    if next.expr == "" {
        msg = if force_ws { "Time zone set to ${tz_label(next.tz_mins)}." } else { "Listing runs after ${stamp(seconds_of(next.from), Bool.False)} UTC. Enter cron or timer and an expression." }
        base = { ..next, lines: [], ok: Bool.True, message: msg }
        if force_ws { bump_ws(base, ws_cmd) } else { base }
    } else {
        match explain(next.expr, next.from, next.tz_mins) {
            Ok(shown) => {
                updated = { ..next, lines: shown.lines, ok: Bool.True, message: "${msg_prefix}${shown.message}" }
                if force_ws {
                    bump_ws(updated, ws_cmd)
                } else if has_ws(before) {
                    bump_ws(updated, next.expr)
                } else {
                    updated
                }
            }
            Err(message) => Commands.fail(before, message)
        }
    }
}

seconds_of : [Unset, At(U64)] -> U64
seconds_of = |from| match from {
    At(seconds) => seconds
    Unset => 0
}

explain : Str, [Unset, At(U64)], I64 -> Try({ lines : List(Str), message : Str }, Str)
explain = |expr, from, tz_mins| {
    rest = List.drop_first(Str.split_on(expr, " "), 1)
    match parse_spec_expr(expr) {
        Err(message) => Err(message)
        Ok(spec) => {
            reading = "Reads: ${describe(spec)}"
            fields = if spec.timer { "OnCalendar: ${Str.join_with(rest, " ")}" } else { "Cron fields: ${Str.join_with(rest, " ")}" }
            run_lines = match from {
                Unset => ["Enter from and a UTC time, like from 2026-12-11T10:00, to list the next runs."]
                At(start) => {
                    found = upcoming(spec, start, 5)
                    lbl = tz_label(tz_mins)
                    heading = "Next runs after ${stamp(shift_secs(start, tz_mins), spec.timer)} ${lbl}:"
                    if List.is_empty(found) {
                        [heading, "none in the next 12 years"]
                    } else {
                        List.prepend(List.map(found, |t| if tz_mins == 0 { stamp(t, spec.timer) } else { "${stamp(shift_secs(t, tz_mins), spec.timer)} ${lbl} (UTC ${stamp(t, spec.timer)})" }), heading)
                    }
                }
            }
            message = if either(spec) and !spec.dom_any and !spec.dow_any {
                "Both day of month and day of week are set, so cron runs on a day when either one matches, not only when both do."
            } else if spec.timer {
                "systemd runs on a day only when the weekday and the date both match. Times are UTC here; systemd uses the machine's time zone unless the line names one."
            } else if tz_mins != 0 {
                "Showing run times in ${tz_label(tz_mins)} alongside UTC."
            } else {
                "Times are UTC here; cron uses the machine's time zone."
            }
            Ok({ lines: List.concat([reading, fields], run_lines), message })
        }
    }
}

# --- Parsing ---

month_names : List(Str)
month_names = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"]

day_names : List(Str)
day_names = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"]

## Names count from `base`: months from 1, weekdays from 0.
Names : { list : List(Str), base : U64 }

no_names : Names
no_names = { list: [], base: 0 }

cron : List(Str) -> Try(Spec, Str)
cron = |fields| match fields {
    ["@yearly"] | ["@annually"] => cron(["0", "0", "1", "1", "*"])
    ["@monthly"] => cron(["0", "0", "1", "*", "*"])
    ["@weekly"] => cron(["0", "0", "*", "*", "0"])
    ["@daily"] | ["@midnight"] => cron(["0", "0", "*", "*", "*"])
    ["@hourly"] => cron(["0", "*", "*", "*", "*"])
    ["@reboot"] => Err("@reboot runs once when the machine starts, so it has no next run time.")
    [minute, hour, dom, month, dow] => {
        parts = (
            field("minute", minute, 0, 59, no_names, "-"),
            field("hour", hour, 0, 23, no_names, "-"),
            field("day of month", dom, 1, 31, no_names, "-"),
            field("month", month, 1, 12, { list: month_names, base: 1 }, "-"),
            field("day of week", dow, 0, 7, { list: day_names, base: 0 }, "-"),
        )
        match parts {
            (Ok(minutes), Ok(hours), Ok(days), Ok(months), Ok(weekdays)) => Ok({
                seconds: only(60, 0),
                minutes,
                hours,
                days,
                months,
                weekdays: fold_sunday(weekdays),
                years: [],
                rule: Either,
                dom_any: Str.starts_with(dom, "*") or dom == "?",
                dow_any: Str.starts_with(dow, "*") or dow == "?",
                timer: Bool.False,
            })
            (Err(e), _, _, _, _) => Err(e)
            (_, Err(e), _, _, _) => Err(e)
            (_, _, Err(e), _, _) => Err(e)
            (_, _, _, Err(e), _) => Err(e)
            (_, _, _, _, Err(e)) => Err(e)
        }
    }
    _ => Err("Cron needs five fields: minute, hour, day of month, month and day of week, like cron 0 9 * * 1-5. This has ${List.len(fields).to_str()}.")
}

## Cron allows 7 for Sunday as well as 0.
fold_sunday : List(Bool) -> List(Bool)
fold_sunday = |weekdays| {
    sunday = (List.get(weekdays, 0) ?? Bool.False) or (List.get(weekdays, 7) ?? Bool.False)
    List.set(List.take_first(weekdays, 7), 0, sunday) ?? weekdays
}

only : U64, U64 -> List(Bool)
only = |size, chosen| List.map(upto(size), |i| i == chosen)

## 0, 1, … up to but not including `n`.
upto : U64 -> List(U64)
upto = |n| List.map_with_index(List.repeat(0, n), |_, i| i)

either : Spec -> Bool
either = |spec| match spec.rule {
    Either => Bool.True
    Both => Bool.False
}


timer : List(Str) -> Try(Spec, Str)
timer = |words| match words {
    ["minutely"] => timer(["*-*-*", "*:*:00"])
    ["hourly"] => timer(["*-*-*", "*:00:00"])
    ["daily"] => timer(["*-*-*", "00:00:00"])
    ["weekly"] => timer(["Mon", "*-*-*", "00:00:00"])
    ["monthly"] => timer(["*-*-01", "00:00:00"])
    ["yearly"] | ["annually"] => timer(["*-01-01", "00:00:00"])
    ["quarterly"] => timer(["*-01,04,07,10-01", "00:00:00"])
    ["semiannually"] => timer(["*-01,07-01", "00:00:00"])
    [] => Err("Enter timer and an OnCalendar line, like timer Mon..Fri *-*-* 09:00.")
    _ => {
        first = List.first(words) ?? ""
        has_day = List.any(Str.to_utf8(first), |c| (c >= 65 and c <= 90) or (c >= 97 and c <= 122))
        day_word = if has_day { first } else { "*" }
        others = if has_day { List.drop_first(words, 1) } else { words }
        date_word = List.find_first(others, |w| Str.contains(w, "-") and !Str.contains(w, ":")) ?? "*-*-*"
        time_word = List.find_first(others, |w| Str.contains(w, ":")) ?? "00:00:00"
        known = List.len(List.keep_if(others, |w| w == date_word or w == time_word))
        if List.len(others) > 2 or known != List.len(others) {
            Err("Read the OnCalendar line as weekdays, then year-month-day, then hour:minute[:second], like Mon..Fri *-*-* 09:00. Time zones and ~ last-day dates are not supported.")
        } else {
            calendar(day_word, date_word, time_word)
        }
    }
}

calendar : Str, Str, Str -> Try(Spec, Str)
calendar = |day_word, date_word, time_word| {
    dates = Str.split_on(date_word, "-")
    clock = Str.split_on(time_word, ":")
    ymd = match dates {
        [y, m, d] => Ok((y, m, d))
        [m, d] => Ok(("*", m, d))
        _ => Err("Write the date as year-month-day or month-day, like *-*-01 or 12-25.")
    }
    hms = match clock {
        [h, m] => Ok((h, m, "00"))
        [h, m, s] => Ok((h, m, s))
        _ => Err("Write the time as hour:minute or hour:minute:second, like 09:00.")
    }
    match ymd {
        Err(e) => Err(e)
        Ok((y, mo, d)) => match hms {
            Err(e) => Err(e)
            Ok((h, mi, s)) => {
            parts = (
                field("year", y, 1970, 9999, no_names, ".."),
                field("month", mo, 1, 12, no_names, ".."),
                field("day", d, 1, 31, no_names, ".."),
                field("hour", h, 0, 23, no_names, ".."),
                field("minute", mi, 0, 59, no_names, ".."),
                field("second", s, 0, 59, no_names, ".."),
            )
            weekday_set = field("weekday", day_word, 0, 6, { list: day_names, base: 0 }, "..")
            match (parts, weekday_set) {
                ((Ok(years), Ok(months), Ok(days), Ok(hours), Ok(minutes), Ok(seconds)), Ok(weekdays)) => Ok({
                    seconds,
                    minutes,
                    hours,
                    days,
                    months,
                    weekdays,
                    years,
                    rule: Both,
                    dom_any: d == "*",
                    dow_any: day_word == "*",
                    timer: Bool.True,
                })
                ((Err(e), _, _, _, _, _), _) => Err(e)
                ((_, Err(e), _, _, _, _), _) => Err(e)
                ((_, _, Err(e), _, _, _), _) => Err(e)
                ((_, _, _, Err(e), _, _), _) => Err(e)
                ((_, _, _, _, Err(e), _), _) => Err(e)
                ((_, _, _, _, _, Err(e)), _) => Err(e)
                (_, Err(e)) => Err(e)
            }
        }
        }
    }
}

## One field: comma-separated items, each `*`, a value, a range or either
## with a `/step`. Returns a flag for every value from 0 to `high`.
field : Str, Str, U64, U64, Names, Str -> Try(List(Bool), Str)
field = |label, text, low, high, names, dash| {
    empty = List.repeat(Bool.False, high + 1)
    List.fold(Str.split_on(text, ","), Ok(empty), |acc, item| match acc {
        Ok(set) => item_of(label, item, low, high, names, dash, set)
        Err(e) => Err(e)
    })
}

item_of : Str, Str, U64, U64, Names, Str, List(Bool) -> Try(List(Bool), Str)
item_of = |label, item, low, high, names, dash, set| {
    halves = Str.split_on(item, "/")
    base = List.first(halves) ?? ""
    step = match halves {
        [_] => Ok(1)
        [_, n] => match value(n, no_names) {
            Ok(k) if k >= 1 => Ok(k)
            _ => Err("Use a step of 1 or more after / in the ${label} field, not ${n}.")
        }
        _ => Err("Use one / per item in the ${label} field.")
    }
    span = if base == "*" {
        Ok((low, high))
    } else {
        ends = Str.split_on(base, dash)
        match ends {
            [one] => match value(one, names) {
                Ok(v) => if List.len(halves) == 2 { Ok((v, high)) } else { Ok((v, v)) }
                Err(_) => Err("Can't read ${quote(one)} in the ${label} field.")
            }
            [a, b] => match (value(a, names), value(b, names)) {
                (Ok(x), Ok(y)) => if x > y { Err("The ${label} range ${base} runs backwards.") } else { Ok((x, y)) }
                _ => Err("Can't read ${quote(base)} in the ${label} field.")
            }
            _ => Err("Can't read ${quote(base)} in the ${label} field.")
        }
    }
    match span {
        Err(e) => Err(e)
        Ok((from_value, to_value)) => match step {
            Err(e) => Err(e)
            Ok(k) => {
            if from_value < low or to_value > high {
                Err("The ${label} must be from ${low.to_str()} to ${high.to_str()}, not ${base}.")
            } else {
                Ok(mark(set, from_value, to_value, k))
            }
        }
        }
    }
}

quote : Str -> Str
quote = |text| if text == "" { "an empty item" } else { "'${text}'" }

mark : List(Bool), U64, U64, U64 -> List(Bool)
mark = |set, from_value, to_value, k| if from_value > to_value { set } else { mark(List.set(set, from_value, Bool.True) ?? set, from_value + k, to_value, k) }

## A number, or a three-letter name, in any case.
value : Str, Names -> Try(U64, [Invalid])
value = |text, names| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) <= 4 {
        match number(bytes) {
            Ok(v) => Ok(v)
            Err(_) => match_name(bytes, names)
        }
    } else {
        match_name(bytes, names)
    }
}

match_name : List(U8), Names -> Try(U64, [Invalid])
match_name = |bytes, names| {
    low = List.map(bytes, |c| if c >= 65 and c <= 90 { c + 32 } else { c })
    lower = Str.from_utf8_lossy(List.take_first(low, 3))
    full = List.len(low) == 3 or (List.len(low) > 3 and match index_of(full_names, Str.from_utf8_lossy(low), 0) { Ok(_) => Bool.True, Err(_) => Bool.False })
    match index_of(names.list, lower, 0) {
        Ok(i) if full => Ok(i + names.base)
        _ => Err(Invalid)
    }
}

full_names : List(Str)
full_names = ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"]

index_of : List(Str), Str, U64 -> Try(U64, [Missing])
index_of = |items, wanted, i| match List.get(items, i) {
    Ok(item) => if item == wanted { Ok(i) } else { index_of(items, wanted, i + 1) }
    Err(_) => Err(Missing)
}

# --- Next runs ---

upcoming : Spec, U64, U64 -> List(U64)
upcoming = |spec, start, wanted| gather(spec, day_times(spec), (start + 1) / 86400 + 4383, start, wanted, [])

## Every run is looked for within twelve years of the first instant, not of the run before it.
gather : Spec, List(U64), U64, U64, U64, List(U64) -> List(U64)
gather = |spec, times, last, after, left, found| {
    if left == 0 {
        found
    } else {
        match next_after(spec, times, after, last) {
            Ok(t) => gather(spec, times, last, t, left - 1, List.append(found, t))
            Err(_) => found
        }
    }
}

## Every second of a day that the time fields allow, in order.
day_times : Spec -> List(U64)
day_times = |spec| List.fold(members(spec.hours), [], |acc, h| List.fold(members(spec.minutes), acc, |inner, m| List.concat(inner, List.map(members(spec.seconds), |s| h * 3600 + m * 60 + s))))

## Look ahead a day at a time, up to the given last day.
next_after : Spec, List(U64), U64, U64 -> Try(U64, [None])
next_after = |spec, times, t, last| {
    first = t + 1
    seek(spec, times, first / 86400, first % 86400, last)
}

seek : Spec, List(U64), U64, U64, U64 -> Try(U64, [None])
seek = |spec, times, day, from_second, last| {
    if day > last or day >= 2932897 {
        Err(None)
    } else if matches(spec, day) {
        match List.find_first(times, |s| s >= from_second) {
            Ok(s) => Ok(day * 86400 + s)
            Err(_) => seek(spec, times, day + 1, 0, last)
        }
    } else {
        seek(spec, times, day + 1, 0, last)
    }
}

flag : List(Bool), U64 -> Bool
flag = |set, i| List.get(set, i) ?? Bool.False

matches : Spec, U64 -> Bool
matches = |spec, day| {
    c = civil(day * 86400)
    weekday = (day + 4) % 7
    year_ok = List.is_empty(spec.years) or flag(spec.years, c.year)
    dom = flag(spec.days, c.day)
    dow = flag(spec.weekdays, weekday)
    day_ok = match spec.rule {
        Both => dom and dow
        Either => if spec.dom_any or spec.dow_any { dom and dow } else { dom or dow }
    }
    year_ok and flag(spec.months, c.month) and day_ok
}

# --- Description ---

members : List(Bool) -> List(U64)
members = |set| List.keep_if(upto(List.len(set)), |i| flag(set, i))

## Join with commas and a final "and".
listed : List(Str) -> Str
listed = |items| match items {
    [] => ""
    [one] => one
    _ => "${Str.join_with(List.drop_last(items, 1), ", ")} and ${List.last(items) ?? ""}"
}

RunFmt : [Pad2, Dec, Weekday, Month]

fmt_run : U64, RunFmt -> Str
fmt_run = |v, fmt| match fmt {
    Pad2 => pad2(v)
    Dec => v.to_str()
    Weekday => List.get(weekday_titles, v) ?? ""
    Month => List.get(month_titles, v - 1) ?? ""
}

## Runs of three or more consecutive values as a–b, formatted by `fmt`.
runs : List(U64), RunFmt -> Str
runs = |values, fmt| {
    merged = List.fold(values, [], |acc, v| match List.last(acc) {
        Ok(g) if g.last + 1 == v => List.set(acc, List.len(acc) - 1, { first: g.first, last: v }) ?? acc
        _ => List.append(acc, { first: v, last: v })
    })
    groups = List.fold(merged, [], |acc, g| if g.last == g.first + 1 { List.concat(acc, [{ first: g.first, last: g.first }, { first: g.last, last: g.last }]) } else { List.append(acc, g) })
    listed(List.map(groups, |g| if g.first == g.last { fmt_run(g.first, fmt) } else { "${fmt_run(g.first, fmt)}–${fmt_run(g.last, fmt)}" }))
}

describe : Spec -> Str
describe = |spec| {
    secs = members(spec.seconds)
    mins = members(spec.minutes)
    hrs = members(spec.hours)
    every_minute = List.len(mins) == 60
    every_hour = List.len(hrs) == 24
    step = List.get(mins, 1) ?? 1
    stepped = if List.len(mins) > 1 and step > 0 and (List.first(mins) ?? 1) == 0 {
        List.len(mins) * step == 60 and List.all(mins, |m| m % step == 0)
    } else {
        Bool.False
    }
    clock_part = if every_minute and every_hour {
        "every minute"
    } else if every_hour and stepped {
        "every ${step.to_str()} minutes"
    } else if List.len(mins) == 1 and every_hour {
        "at :${pad2(List.first(mins) ?? 0)} past every hour"
    } else if List.len(mins) == 1 and List.len(hrs) <= 4 {
        listed(List.map(hrs, |h| "${pad2(h)}:${pad2(List.first(mins) ?? 0)}"))
    } else if List.len(mins) == 1 {
        "at :${pad2(List.first(mins) ?? 0)} past hours ${runs(hrs, Pad2)}"
    } else if every_minute {
        "every minute of hours ${runs(hrs, Pad2)}"
    } else if every_hour {
        "at minutes ${runs(mins, Dec)} past every hour"
    } else {
        "at minutes ${runs(mins, Dec)} past hours ${runs(hrs, Pad2)}"
    }
    second_part = if secs == [0] { "" } else if List.len(secs) == 60 { ", every second" } else { ", at second ${runs(secs, Dec)}" }
    days = members(spec.days)
    dom_text = "${if List.len(days) == 1 { "day" } else { "days" }} ${runs(days, Dec)}"
    ranked = List.map(members(spec.weekdays), |w| (w + 6) % 7)
    sorted_ranks = List.keep_if(upto(7), |r| List.contains(ranked, r))
    dow_text = runs(sorted_ranks, Weekday)
    all_days = List.len(days) == 31
    all_weekdays = List.len(sorted_ranks) == 7
    dom_set = if either(spec) { !spec.dom_any } else { !all_days }
    dow_set = if either(spec) { !spec.dow_any } else { !all_weekdays }
    day_part = if dom_set and dow_set {
        if either(spec) { "on ${dom_text} or on ${dow_text}" } else { "on ${dom_text} when it falls on ${dow_text}" }
    } else if dow_set {
        dow_text
    } else if dom_set {
        "on ${dom_text}"
    } else {
        "every day"
    }
    month_list = members(spec.months)
    month_part = if List.len(month_list) == 12 { if dom_set and !dow_set { " of every month" } else { "" } } else { " in ${runs(month_list, Month)}" }
    year_list = members(spec.years)
    year_part = if List.is_empty(spec.years) or List.len(year_list) == 8030 { "" } else { " in ${runs(year_list, Dec)}" }
    when = if day_part == "every day" and month_part == "" and every_hour { "" } else { " ${day_part}" }
    "${clock_part}${second_part}${when}${month_part}${year_part}"
}

weekday_titles : List(Str)
weekday_titles = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"]

month_titles : List(Str)
month_titles = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"]

# --- Calendar ---

## Civil date from Unix seconds (Howard Hinnant's days-to-civil algorithm).
civil : U64 -> { year : U64, month : U64, day : U64 }
civil = |seconds| {
    z = seconds / 86400 + 719468
    era = z / 146097
    doe = z - era * 146097
    yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365
    doy = doe - (365 * yoe + yoe / 4 - yoe / 100)
    mp = (5 * doy + 2) / 153
    d = doy - (153 * mp + 2) / 5 + 1
    m = if mp < 10 { mp + 3 } else { mp - 9 }
    y = yoe + era * 400
    { year: if m <= 2 { y + 1 } else { y }, month: m, day: d }
}

## Days since 1970-01-01 for a civil date in 1970 or later.
days_from : U64, U64, U64 -> U64
days_from = |year, month, day| {
    y = if month <= 2 { year - 1 } else { year }
    era = y / 400
    yoe = y - era * 400
    mp = if month > 2 { month - 3 } else { month + 9 }
    doy = (153 * mp + 2) / 5 + day - 1
    doe = yoe * 365 + yoe / 4 - yoe / 100 + doy
    era * 146097 + doe - 719468
}

pad2 : U64 -> Str
pad2 = |n| RocText.zero_pad(n, 2)

short_days : List(Str)
short_days = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]

## Like Mon 2026-12-14 09:00, with seconds for systemd timers.
stamp : U64, Bool -> Str
stamp = |seconds, with_seconds| {
    c = civil(seconds)
    s = seconds % 86400
    name = List.get(short_days, (seconds / 86400 + 4) % 7) ?? ""
    tail = if with_seconds { ":${pad2(s % 60)}" } else { "" }
    "${name} ${c.year.to_str()}-${pad2(c.month)}-${pad2(c.day)} ${pad2(s / 3600)}:${pad2(s % 3600 / 60)}${tail}"
}

at : List(U8), U64 -> U8
at = |bytes, i| List.get(bytes, i) ?? 0

number : List(U8) -> Try(U64, [Invalid])
number = |bytes| if !List.is_empty(bytes) and List.len(bytes) <= 18 and List.all(bytes, |b| b >= 48 and b <= 57) { Ok(List.fold(bytes, 0, |acc, b| acc * 10 + (b - 48).to_u64())) } else { Err(Invalid) }

## Unix seconds from 2026-12-11 or 2026-12-11T10:00[:00][Z].
moment : Str -> Try(U64, [Invalid])
moment = |text| {
    bytes = Str.to_utf8(text)
    no_zone = if (List.last(bytes) ?? 0) == 90 { List.drop_last(bytes, 1) } else { bytes }
    day_part = List.take_first(no_zone, 10)
    clock_part = List.drop_first(no_zone, 11)
    has_clock = List.len(no_zone) > 10
    if List.len(day_part) != 10 or at(day_part, 4) != 45 or at(day_part, 7) != 45 or (has_clock and at(no_zone, 10) != 84 and at(no_zone, 10) != 32) {
        Err(Invalid)
    } else {
        match (number(List.take_first(day_part, 4)), number(List.sublist(day_part, { start: 5, len: 2 })), number(List.sublist(day_part, { start: 8, len: 2 }))) {
            (Ok(year), Ok(month), Ok(day)) if year >= 1970 and month >= 1 and month <= 12 and day >= 1 and day <= month_days(year, month) => {
                match clock_of(clock_part, has_clock) {
                    Ok(extra) => Ok(days_from(year, month, day) * 86400 + extra)
                    Err(_) => Err(Invalid)
                }
            }
            _ => Err(Invalid)
        }
    }
}

clock_of : List(U8), Bool -> Try(U64, [Invalid])
clock_of = |bytes, has_clock| {
    if !has_clock {
        Ok(0)
    } else if (List.len(bytes) == 5 or List.len(bytes) == 8) and at(bytes, 2) == 58 and (List.len(bytes) == 5 or at(bytes, 5) == 58) {
        seconds_part = if List.len(bytes) == 8 { number(List.sublist(bytes, { start: 6, len: 2 })) } else { Ok(0) }
        match (number(List.take_first(bytes, 2)), number(List.sublist(bytes, { start: 3, len: 2 })), seconds_part) {
            (Ok(h), Ok(m), Ok(s)) if h < 24 and m < 60 and s < 60 => Ok(h * 3600 + m * 60 + s)
            _ => Err(Invalid)
        }
    } else {
        Err(Invalid)
    }
}

month_days : U64, U64 -> U64
month_days = |year, month| {
    leap = (year % 4 == 0 and year % 100 != 0) or year % 400 == 0
    if month == 2 {
        if leap { 29 } else { 28 }
    } else if month == 4 or month == 6 or month == 9 or month == 11 {
        30
    } else {
        31
    }
}

# --- Records, Graph Plan & Snapshots ---

json_bool_str : Bool -> Str
json_bool_str = |b| if b { "true" } else { "false" }

json_str_list : List(Str) -> Str
json_str_list = |items| "[${Str.join_with(List.map(items, Line.json_quote), ",")}]"

json_presets : List(Preset) -> Str
json_presets = |presets| "[${Str.join_with(List.map(presets, |p| "{\"name\":${Line.json_quote(p.name)},\"command\":${Line.json_quote(p.command)}}"), ",")}]"

effective_rev : Model -> U64
effective_rev = |model| if model.ws_rev > 0 { model.ws_rev } else if model.expr != "" or model.from != Unset or model.game_round != 0 or model.arc_status != 0 or model.meta_debt != 0 or model.meta_tier != 1 { 1 } else { 0 }

effective_history : Model -> List(Str)
effective_history = |model| {
    if !List.is_empty(model.ws_history) {
        model.ws_history
    } else if model.expr != "" {
        [model.expr]
    } else {
        []
    }
}

persistence_hint : Model -> Str
persistence_hint = |model| {
    if model.pinned {
        "pinned_permanent"
    } else if model.expr == "" and model.from == Unset and List.is_empty(model.presets) and List.is_empty(model.ws_history) and model.tz_mins == 0 and model.game_round == 0 and model.arc_status == 0 and model.meta_debt == 0 and model.meta_tier == 1 {
        "ephemeral"
    } else {
        "auto_saved"
    }
}

workspace_export_str : Model -> Str
workspace_export_str = |model| {
    hist = effective_history(model)
    "{\"schema\":\"id.workspace/v1\",\"app_id\":${Line.json_quote(app_id)},\"rev\":${effective_rev(model).to_str()},\"pinned\":${json_bool_str(model.pinned)},\"preset_count\":${List.len(model.presets).to_str()},\"history_count\":${List.len(hist).to_str()},\"presets\":${json_presets(model.presets)},\"history\":${json_str_list(hist)}}"
}

graph_proposal_str : Model -> Str
graph_proposal_str = |model|
    Graph.workspace_proposal({ app_id, snapshot: snapshot(model), persistence_hint: persistence_hint(model), rev: effective_rev(model), pinned: model.pinned, presets: model.presets })

records : Model -> Str
records = |model| {
    "{\"app_id\":${Line.json_quote(app_id)},\"message\":${Line.json_quote(model.message)},\"ok\":${json_bool_str(model.ok)},\"lines\":${json_str_list(model.lines)},\"workspace_schema\":\"id.workspace/v1\",\"persistence_hint\":${Line.json_quote(persistence_hint(model))},\"workspace_export\":${workspace_export_str(model)},\"graph_proposal\":${Line.json_quote(graph_proposal_str(model))}}"
}

legacy_snapshot : Model -> Str
legacy_snapshot = |model| {
    from_line = match model.from {
        At(seconds) => "from ${seconds.to_str()}"
        Unset => "from unset"
    }
    ok_line = if model.ok { "ok 1" } else { "ok 0" }
    Str.join_with(["cron-explain 1", from_line, "expr ${model.expr}", ok_line, "message ${model.message}"], "\n")
}

snapshot : Model -> Str
snapshot = |model| {
    if !has_ws(model) {
        legacy_snapshot(model)
    } else {
        from_val = match model.from {
            At(seconds) => seconds.to_str()
            Unset => "unset"
        }
        meta_suffix = if model.meta_tier == 1 and model.meta_debt == 0 { "" } else { ",\"meta_tier\":${model.meta_tier.to_str()},\"meta_debt\":${model.meta_debt.to_str()}" }
        "{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":${Line.json_quote(app_id)},\"from\":${Line.json_quote(from_val)},\"expr\":${Line.json_quote(model.expr)},\"tz_mins\":${model.tz_mins.to_str()},\"lines\":${json_str_list(model.lines)},\"ok\":${json_bool_str(model.ok)},\"message\":${Line.json_quote(model.message)},\"pinned\":${json_bool_str(model.pinned)},\"ws_rev\":${model.ws_rev.to_str()},\"presets\":${json_presets(model.presets)},\"history\":${json_str_list(model.ws_history)},\"game_seed\":${model.game_seed.to_str()},\"game_round\":${model.game_round.to_str()},\"game_score\":${model.game_score.to_str()},\"game_streak\":${model.game_streak.to_str()},\"game_lives\":${model.game_lives.to_str()},\"game_answer\":${model.game_answer.to_str()},\"game_hint\":${model.game_hint.to_str()},\"arc_level\":${model.arc_level.to_str()},\"arc_score\":${model.arc_score.to_str()},\"arc_lives\":${model.arc_lives.to_str()},\"arc_tries\":${model.arc_tries.to_str()},\"arc_status\":${model.arc_status.to_str()},\"arc_hints\":${model.arc_hints.to_str()},\"arc_streak\":${model.arc_streak.to_str()},\"arc_pick\":${model.arc_pick.to_str()}${meta_suffix}}"
    }
}

json_str : RocJson, Str -> Str
json_str = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_string(v) {
        Ok(s) => s
        Err(_) => ""
    }
    Err(_) => ""
}

json_bool : RocJson, Str, Bool -> Bool
json_bool = |doc, key, fallback| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_bool(v) { Ok(b) => b, Err(_) => fallback }
    Err(_) => fallback
}

parse_tz_mins : Str -> Try(I64, [Invalid])
parse_tz_mins = |s| {
    bs = Str.to_utf8(s)
    if at(bs, 0) == 45 {
        match number(List.drop_first(bs, 1)) {
            Ok(u) if u <= 720 => Ok(0 - u.to_i64_wrap())
            _ => Err(Invalid)
        }
    } else {
        match number(bs) {
            Ok(u) if u <= 840 => Ok(u.to_i64_wrap())
            _ => Err(Invalid)
        }
    }
}

json_arr : RocJson, Str -> List(RocJson)
json_arr = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_array(v) {
        Ok(items) => items
        Err(_) => []
    }
    Err(_) => []
}

json_str_items : RocJson, Str, U64 -> List(Str)
json_str_items = |doc, key, cap| List.fold(List.take_first(json_arr(doc, key), cap), [], |acc, item| match RocJson.as_string(item) {
    Ok(s) if Str.count_utf8_bytes(s) <= limit => List.append(acc, s)
    _ => acc
})

json_u64 : RocJson, Str, U64 -> U64
json_u64 = |doc, key, cap| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(s) => match number(Str.to_utf8(s)) {
            Ok(n) if n <= cap => n
            _ => 0
        }
        Err(_) => 0
    }
    Err(_) => 0
}

json_i64 : RocJson, Str -> I64
json_i64 = |doc, key| match RocJson.get(doc, key) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(s) => {
            bs = Str.to_utf8(s)
            if at(bs, 0) == 45 {
                match number(List.drop_first(bs, 1)) {
                    Ok(n) if n <= 100000 => 0 - n.to_i64_wrap()
                    _ => 0
                }
            } else {
                match number(bs) {
                    Ok(n) if n <= 100000 => n.to_i64_wrap()
                    _ => 0
                }
            }
        }
        Err(_) => 0
    }
    Err(_) => 0
}

restore_json : Str -> Model
restore_json = |text| match RocJson.decode_bounded(text, 65536) {
    Err(_) => init(0)
    Ok(doc) => {
        if json_str(doc, "schema") != "id.workspace/v1" or json_str(doc, "app_id") != app_id {
            init(0)
        } else {
            from_str = json_str(doc, "from")
            from_val = if from_str == "" or from_str == "unset" {
                Ok(Unset)
            } else {
                match number(Str.to_utf8(from_str)) {
                    Ok(secs) if secs < 253402300800 => Ok(At(secs))
                    _ => Err(Invalid)
                }
            }
            tz_mins = match RocJson.get(doc, "tz_mins") {
                Ok(v) => match RocJson.as_number(v) {
                    Ok(s) => parse_tz_mins(s)
                    Err(_) => Err(Invalid)
                }
                Err(_) => Ok(0)
            }
            match (from_val, tz_mins) {
                (Ok(from), Ok(tz)) => {
                    expr = json_str(doc, "expr")
                    restored_lines = json_str_items(doc, "lines", 64)
                    msg = json_str(doc, "message")
                    ok_val = json_bool(doc, "ok", Bool.True)
                    pinned = json_bool(doc, "pinned", Bool.False)
                    ws_rev = match RocJson.get(doc, "ws_rev") {
                        Ok(v) => match RocJson.as_number(v) {
                            Ok(s) => match number(Str.to_utf8(s)) {
                                Ok(n) if n <= 999999999999999999 => n
                                _ => 0
                            }
                            Err(_) => 0
                        }
                        Err(_) => 0
                    }
                    presets = List.fold(List.take_first(json_arr(doc, "presets"), max_presets), [], |acc, item| {
                        pname = json_str(item, "name")
                        pcmd = json_str(item, "command")
                        if is_valid_name(pname) and pcmd != "" and Str.count_utf8_bytes(pcmd) <= limit and !has_preset(acc, pname) {
                            List.append(acc, { name: pname, command: pcmd })
                        } else {
                            acc
                        }
                    })
                    ws_history = json_str_items(doc, "history", max_history)
                    meta_tier_raw = json_u64(doc, "meta_tier", 5)
                    meta_tier = match RocJson.get(doc, "meta_tier") { Ok(_) => meta_tier_raw, Err(_) => 1 }
                    meta_debt_raw = json_u64(doc, "meta_debt", debt_cap)
                    raw_round = json_u64(doc, "game_round", 6)
                    raw_seed = json_u64(doc, "game_seed", 999999)
                    raw_ganswer = json_u64(doc, "game_answer", 4)
                    raw_gscore = json_i64(doc, "game_score")
                    quiz_ok = if raw_round == 0 {
                        Bool.True
                    } else if raw_seed == 0 or raw_gscore > 500 or raw_gscore < -500 {
                        Bool.False
                    } else if raw_round <= 5 {
                        json_u64(doc, "game_lives", 4) >= 1 and json_u64(doc, "game_streak", 5) <= raw_round and (raw_ganswer == 0 or raw_ganswer == challenge_answer_for(raw_seed, raw_round))
                    } else {
                        raw_ganswer == 0 and json_u64(doc, "game_streak", 5) <= 5
                    }
                    game_round = if quiz_ok { raw_round } else { 0 }
                    raw_status = json_u64(doc, "arc_status", 3)
                    raw_level = json_u64(doc, "arc_level", 8)
                    raw_ascore = json_u64(doc, "arc_score", 999999999)
                    arc_ok = if raw_status == 0 {
                        Bool.True
                    } else if raw_level == 0 or raw_ascore > 2020 or json_u64(doc, "arc_hints", 1) > 1 {
                        Bool.False
                    } else if raw_status == 1 {
                        json_u64(doc, "arc_lives", 4) >= 1 and json_u64(doc, "arc_tries", 3) >= 1 and json_u64(doc, "arc_streak", 8) < raw_level and raw_ascore <= (raw_level - 1) * 300
                    } else if raw_status == 2 {
                        raw_level == 8 and json_u64(doc, "arc_lives", 4) >= 1 and json_u64(doc, "arc_tries", 3) >= 1 and json_u64(doc, "arc_streak", 8) >= 1
                    } else {
                        json_u64(doc, "arc_lives", 4) == 0 and json_u64(doc, "arc_tries", 3) == 0 and json_u64(doc, "arc_streak", 8) == 0
                    }
                    arc_status = if arc_ok and game_round == 0 { raw_status } else { 0 }
                    meta_debt = if raw_round > 5 or raw_status == 2 or raw_status == 3 { 0 } else { meta_debt_raw }
                    {
                        expr,
                        from,
                        tz_mins: tz,
                        lines: restored_lines,
                        ok: ok_val,
                        message: if msg == "" { help } else { msg },
                        presets,
                        pinned,
                        ws_rev,
                        ws_history,
                        game_seed: if game_round == 0 { 0 } else { raw_seed },
                        game_round,
                        game_score: if game_round == 0 { 0 } else { raw_gscore },
                        game_streak: if game_round == 0 { 0 } else { json_u64(doc, "game_streak", 5) },
                        game_lives: if game_round == 0 { 0 } else { json_u64(doc, "game_lives", 4) },
                        game_answer: if game_round == 0 { 0 } else { raw_ganswer },
                        game_hint: if game_round == 0 { 0 } else { json_u64(doc, "game_hint", 2) },
                        arc_level: if arc_status == 0 { 0 } else { raw_level },
                        arc_score: if arc_status == 0 { 0 } else { raw_ascore },
                        arc_lives: if arc_status == 0 { 3 } else { json_u64(doc, "arc_lives", 4) },
                        arc_tries: if arc_status == 0 { 3 } else { json_u64(doc, "arc_tries", 3) },
                        arc_status,
                        arc_hints: if arc_status == 0 { 0 } else { json_u64(doc, "arc_hints", 1) },
                        arc_streak: if arc_status == 0 { 0 } else { json_u64(doc, "arc_streak", 8) },
                        arc_pick: if arc_status == 0 or json_u64(doc, "arc_pick", 999999) == 0 { 1 } else { json_u64(doc, "arc_pick", 999999) },
                        meta_tier,
                        meta_debt,
                    }
                }
                _ => init(0)
            }
        }
    }
}

restore : Str -> Model
restore = |text| {
    if text == "" or Str.count_utf8_bytes(text) > 65536 {
        init(0)
    } else if Str.starts_with(text, "{") {
        restore_json(text)
    } else {
        rebuilt = match Str.split_on(text, "\n") {
            ["cron-explain 1", from_line, expr_line, ok_line, message_line] => {
                from_value = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(from_line), 5))
                clocked = if from_line == "from unset" {
                    Ok(Unset)
                } else {
                    match number(Str.to_utf8(from_value)) {
                        Ok(seconds) if Str.starts_with(from_line, "from ") and seconds < 253402300800 => Ok(At(seconds))
                        _ => Err(Invalid)
                    }
                }
                expr = Str.from_utf8_lossy(List.drop_first(Str.to_utf8(expr_line), 5))
                fits = Str.starts_with(expr_line, "expr ") and Str.starts_with(message_line, "message ") and (ok_line == "ok 1" or ok_line == "ok 0")
                match clocked {
                    Ok(from) if fits => {
                        shown = if expr == "" { Ok([]) } else {
                            match explain(expr, from, 0) {
                                Ok(result) => Ok(result.lines)
                                Err(_) => Err(Invalid)
                            }
                        }
                        match shown {
                            Ok(rows) => Ok({
                                expr,
                                from,
                                tz_mins: 0,
                                lines: rows,
                                ok: ok_line == "ok 1",
                                message: Str.from_utf8_lossy(List.drop_first(Str.to_utf8(message_line), 8)),
                                presets: [],
                                pinned: Bool.False,
                                ws_rev: 0,
                                ws_history: [],
                                game_seed: 0,
                                game_round: 0,
                                game_score: 0,
                                game_streak: 0,
                                game_lives: 0,
                                game_answer: 0,
                                game_hint: 0,
                                arc_level: 0,
                                arc_score: 0,
                                arc_lives: 3,
                                arc_tries: 3,
                                arc_status: 0,
                                arc_hints: 0,
                                arc_streak: 0,
                                arc_pick: 1,
                                meta_tier: 1,
                                meta_debt: 0,
                            })
                            Err(_) => Err(Invalid)
                        }
                    }
                    _ => Err(Invalid)
                }
            }
            _ => Err(Invalid)
        }
        match rebuilt {
            Ok(state) if legacy_snapshot(state) == text => state
            _ => init(0)
        }
    }
}

fixture = update(update(init(0), 1, "from 2026-12-11T10:00"), 1, "cron 0 9 * * 1-5")

# The issue's worked example: 09:00 Monday–Friday, next after Fri 10:00 is Monday.
expect lines(fixture) == [
    "Reads: 09:00 Monday–Friday",
    "Cron fields: 0 9 * * 1-5",
    "Next runs after Fri 2026-12-11 10:00 UTC:",
    "Mon 2026-12-14 09:00",
    "Tue 2026-12-15 09:00",
    "Wed 2026-12-16 09:00",
    "Thu 2026-12-17 09:00",
    "Fri 2026-12-18 09:00",
]
expect lines(update(init(0), 1, "example")) == lines(fixture)
expect fixture.message == "Times are UTC here; cron uses the machine's time zone."

reads : Str -> Str
reads = |command| List.first(lines(update(fixture, 1, command))) ?? ""

expect reads("cron * * * * *") == "Reads: every minute"
expect reads("cron */15 * * * *") == "Reads: every 15 minutes"
expect reads("cron 5 * * * *") == "Reads: at :05 past every hour"
expect reads("cron 0 9,12,15 * * *") == "Reads: 09:00, 12:00 and 15:00 every day"
expect reads("cron 30 2 1 * *") == "Reads: 02:30 on day 1 of every month"
expect reads("cron 0 0 * * 0") == "Reads: 00:00 Sunday"
expect reads("cron 0 0 * * 7") == "Reads: 00:00 Sunday"
expect reads("cron 0 9 * * MON,wed,Fri") == "Reads: 09:00 Monday, Wednesday and Friday"
expect reads("cron 0 10 * * sat,sun") == "Reads: 10:00 Saturday and Sunday"
expect reads("cron 0 0 1 jan-mar *") == "Reads: 00:00 on day 1 in January–March"
expect reads("cron 0 8-18 * * 1-5") == "Reads: at :00 past hours 08–18 Monday–Friday"
expect reads("cron @weekly") == "Reads: 00:00 Sunday"
expect reads("timer Mon..Fri *-*-* 09:00") == "Reads: 09:00 Monday–Friday"
expect reads("timer daily") == "Reads: 00:00 every day"
expect reads("timer Fri *-*-13 00:00") == "Reads: 00:00 on day 13 when it falls on Friday"

# Day of month and day of week together: cron's either-or rule.
expect {
    either_rule = update(fixture, 1, "cron 0 0 13 * 5")
    lines(either_rule) == ["Reads: 00:00 on day 13 or on Friday", "Cron fields: 0 0 13 * 5", "Next runs after Fri 2026-12-11 10:00 UTC:", "Sun 2026-12-13 00:00", "Fri 2026-12-18 00:00", "Fri 2026-12-25 00:00", "Fri 2027-01-01 00:00", "Fri 2027-01-08 00:00"]
    and either_rule.message == "Both day of month and day of week are set, so cron runs on a day when either one matches, not only when both do."
}

# systemd needs both: the next Friday the 13th after 2026-12-11 is in August 2027.
expect List.get(lines(update(fixture, 1, "timer Fri *-*-13 00:00")), 3) == Ok("Fri 2027-08-13 00:00:00")
expect List.get(lines(update(fixture, 1, "cron 0 0 29 2 *")), 3) == Ok("Tue 2028-02-29 00:00")
expect List.get(lines(update(fixture, 1, "cron 0 0 31 2 *")), 3) == Ok("none in the next 12 years")

# Errors name the field and keep the previous view.
expect update(fixture, 1, "cron 61 * * * *").message == "The minute must be from 0 to 59, not 61."
expect update(fixture, 1, "cron * * * * 1-x").message == "Can't read '1-x' in the day of week field."
expect update(fixture, 1, "cron 5-1 * * * *").message == "The minute range 5-1 runs backwards."
expect update(fixture, 1, "cron */0 * * * *").message == "Use a step of 1 or more after / in the minute field, not 0."
expect update(fixture, 1, "cron 0 9 * *").message == "Cron needs five fields: minute, hour, day of month, month and day of week, like cron 0 9 * * 1-5. This has 4."
expect update(fixture, 1, "cron @reboot").message == "@reboot runs once when the machine starts, so it has no next run time."
expect List.all(["cron", "cron 0 24 * * *", "cron 0 0 0 * *", "cron 0 0 * 13 *", "cron 0 0 * * 8", "cron ,", "timer", "timer Mon *-*-* 25:00", "from 2026-02-30", "from", "nonsense"], |command| {
    after = update(fixture, 1, command)
    !after.ok and lines(after) == lines(fixture) and after.expr == fixture.expr
})

# Snapshots restore the same state and view.
expect restore(snapshot(fixture)) == fixture
expect restore(snapshot(update(fixture, 1, "cron 99 * * * *"))) == update(fixture, 1, "cron 99 * * * *")
expect restore(snapshot(update(init(0), 1, "cron 0 9 * * 1-5"))) == update(init(0), 1, "cron 0 9 * * 1-5")
expect restore("cron-explain 1\nfrom unset\nexpr cron 1\nok 1\nmessage x") == init(0)

# M4 Hardened Oracles: timezone offset, named schedules, bounded overlaps, Graph.plan, Dual-Mode snapshot.
expect {
    ist = update(fixture, 1, "tz +05:30")
    ist.ok and List.contains(lines(ist), "Mon 2026-12-14 14:30 UTC+05:30 (UTC Mon 2026-12-14 09:00)")
}

expect {
    m1 = update(update(fixture, 1, "save backup"), 1, "cron 0 9 * * *")
    m2 = update(m1, 1, "save daily9")
    m3 = update(m2, 1, "overlaps 2026-12-14T00:00 24")
    m4 = update(m3, 1, "pin")
    rec = records(m4)
    snap = snapshot(m4)
    restored = restore(snap)
    m3.ok
    and List.contains(lines(m3), "Overlap at Mon 2026-12-14 09:00 UTC: backup, daily9")
    and Str.starts_with(snap, "{")
    and restored == m4
    and Str.starts_with(snapshot(fixture), "cron-explain 1\n")
    and Str.contains(rec, "\"workspace_schema\":\"id.workspace/v1\"")
    and Str.contains(rec, "\"persistence_hint\":\"pinned_permanent\"")
    and Str.contains(rec, "\"graph_proposal\":")
    and Str.contains(records(init(0)), "\"persistence_hint\":\"ephemeral\"")
    and restore("{broken") == init(0)
}

# Regression (M6): out-of-range timezone offsets (-13:00, +15:00) and restore_json tz_mins (-721, 841) are rejected.
expect !update(fixture, 1, "tz -13:00").ok and !update(fixture, 1, "tz +15:00").ok

expect {
    neg = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"cron-explain\",\"from\":\"unset\",\"tz_mins\":-721,\"expr\":\"\",\"lines\":[],\"ok\":true,\"message\":\"\",\"pinned\":false,\"ws_rev\":1,\"presets\":[],\"history\":[]}")
    pos = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"cron-explain\",\"from\":\"unset\",\"tz_mins\":841,\"expr\":\"\",\"lines\":[],\"ok\":true,\"message\":\"\",\"pinned\":false,\"ws_rev\":1,\"presets\":[],\"history\":[]}")
    neg == init(0) and pos == init(0)
}

# Regression (overlaps): hours bounds (0, 169) are rejected.
expect {
    m2 = update(update(update(fixture, 1, "save backup"), 1, "cron 0 9 * * *"), 1, "save daily9")
    !update(m2, 1, "overlaps 2026-12-14T00:00 0").ok and !update(m2, 1, "overlaps 2026-12-14T00:00 169").ok
}

# Regression (F5): U64::MAX ws_rev snapshot restores cleanly and pin does not overflow.
expect {
    m = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"cron-explain\",\"from\":\"unset\",\"tz_mins\":0,\"expr\":\"\",\"lines\":[],\"ok\":true,\"message\":\"\",\"pinned\":false,\"ws_rev\":18446744073709551615,\"presets\":[],\"history\":[]}")
    after = update(m, 1, "pin")
    m.ws_rev == 0
    and after.ok
    and after.pinned
    and after.ws_rev == 1
    and bump_ws({ ..m, ws_rev: 18446744073709551615 }, "pin").ws_rev == 18446744073709551615
}

# Challenge quiz: seeded playthrough to a win (hint costs 25, correct +100).
expect {
    started = update(init(0), 1, "challenge 1")
    hinted = update(started, 1, "hint")
    played = update(update(update(update(update(update(update(update(update(hinted, 1, "answer 3"), 1, "next"), 1, "guess 2"), 1, "next"), 1, "1"), 1, "next"), 1, "answer 4"), 1, "next"), 1, "answer 3")
    List.get(lines(started), 1) == Ok("SCORE: 0  GOAL: 300  Streak: 0  Level: 1  Lives: 3  Tier: 1  Debt: 0  DANGER: Low")
    and List.get(lines(started), 5) == Ok("3) 08:30 every day")
    and List.contains(lines(started), "Buttons: 1 | 2 | 3 | 4 | answer | guess | hint | next | score | quit | help | reset")
    and hinted.game_score == -25
    and List.any(lines(hinted), |row| Str.starts_with(row, "Hint:"))
    and played.game_round == 6
    and played.game_score == 475
    and played.game_lives == 3
    and played.game_streak == 5
    and Str.contains(played.message, "You win!")
    and restore(snapshot(played)) == played
    and restore(snapshot(hinted)) == hinted
}

# Challenge next-run round derives its answer from upcoming/stamp; next skips.
expect {
    round2 = update(update(init(0), 1, "challenge 1"), 1, "next")
    round2.game_round == 2
    and round2.game_lives == 2
    and List.get(lines(round2), 4) == Ok("2) Fri 2026-12-11 10:15")
}

# Three wrong answers lose all lives; next after the end starts a new seed.
expect {
    lost = update(update(update(update(update(update(init(0), 1, "challenge 1"), 1, "answer 1"), 1, "next"), 1, "answer 1"), 1, "next"), 1, "answer 2")
    restarted = update(lost, 1, "next")
    lost.game_round == 6
    and lost.game_lives == 0
    and Str.contains(lost.message, "Game over")
    and !update(lost, 1, "answer 1").ok
    and restarted.game_round == 1
    and restarted.game_seed == 2
    and restarted.game_score == 0
    and restarted.game_lives == 4
    and lost.meta_tier == 0
    and update(restarted, 1, "challenge").game_seed == 2
}

# Legacy snapshots and pre-challenge JSON restore with the quiz inactive.
expect restore(snapshot(fixture)) == fixture and fixture.game_round == 0
expect restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"cron-explain\",\"from\":\"unset\",\"tz_mins\":0,\"expr\":\"\",\"lines\":[],\"ok\":true,\"message\":\"\",\"pinned\":false,\"ws_rev\":1,\"presets\":[],\"history\":[]}").game_round == 0

# Arcade challenge: a full winning campaign (exact answers, streak scoring).
arcade_play : Model, List(Str) -> Model
arcade_play = |model, cmds| List.fold(cmds, model, |acc, line| update(acc, 1, line))

expect {
    won = arcade_play(init(0), ["play", "guess 4", "5", "guess 8", "guess 11", "guess 27", "guess 8", "guess 5", "guess 120"])
    won.arc_status == 2
    and won.arc_level == 8
    and won.arc_lives == 3
    and won.arc_streak == 8
    and won.arc_score > 500
    and Str.contains(won.message, "YOU WIN!")
    and Str.contains(arcade_score_text(won), "YOU WIN")
    and arcade_play(won, ["next"]).arc_level == 1
    and arcade_play(won, ["again"]).arc_status == 1
}

# Three failed rounds (3 tries each) lose all lives; next retries.
expect {
    hurt = arcade_play(init(0), ["play", "guess 999999", "guess 999999", "guess 999999"])
    lost = arcade_play(init(0), List.concat(["play"], List.repeat("guess 999999", 9)))
    hurt.arc_lives == 2 and hurt.arc_tries == 3 and hurt.arc_level == 1
    and lost.arc_status == 3 and lost.arc_lives == 0
    and Str.contains(lost.message, "GAME OVER")
    and arcade_play(lost, ["next"]).arc_status == 1
}

# Hint cost, pick movement, too-high/low + close, DANGER, paused explainer, quit.
expect {
    started = arcade_play(init(0), ["play"])
    hinted = arcade_play(started, ["hint"])
    picked = arcade_play(started, ["+", "+", "+", "guess"])
    low = arcade_play(started, ["guess 3"])
    danger = arcade_play(init(0), List.concat(["play"], List.repeat("guess 999999", 8)))
    paused = arcade_play(started, ["cron 0 9 * * *"])
    quit = arcade_play(arcade_play(init(0), ["play", "guess 4"]), ["quit"])
    Str.contains(view(started), "GOAL round 1/8")
    and Str.contains(view(started), "Buttons: guess | + | - | up | down | enter | hint | score | quit | help | reset")
    and hinted.arc_hints == 1
    and Str.contains(hinted.message, "Hint (15 debt") and hinted.meta_debt == 15
    and picked.arc_level == 2
    and Str.contains(low.message, "Close!")
    and Str.contains(low.message, "too low")
    and List.any(lines(danger), |row| Str.starts_with(row, "DANGER:"))
    and !paused.ok and Str.contains(paused.message, "paused during arcade round 1/8")
    and quit.arc_status == 0 and quit.arc_level == 0
    and arcade_play(started, ["score"]).ok
}

# Arcade state rides in the snapshot; legacy/pre-arcade snapshots restore idle.
expect {
    mid = arcade_play(init(0), ["play", "guess 4", "hint", "up"])
    restored = restore(snapshot(mid))
    restored == mid
    and restored.arc_status == 1 and restored.arc_level == 2 and restored.arc_pick == 11
    and restore(snapshot(fixture)) == fixture and fixture.arc_status == 0
    and restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"cron-explain\",\"from\":\"unset\",\"tz_mins\":0,\"expr\":\"\",\"lines\":[],\"ok\":true,\"message\":\"\",\"pinned\":false,\"ws_rev\":1,\"presets\":[],\"history\":[]}").arc_status == 0
}

# Button-only arcade win (pick moves + bare guess only), grade + escalation.
expect {
    won = arcade_play(init(0), ["play", "+", "+", "+", "guess", "+", "+", "+", "+", "guess", "up", "-", "-", "-", "guess", "up", "guess", "up", "up", "up", "-", "-", "-", "-", "guess", "up", "-", "-", "-", "guess", "+", "+", "+", "+", "guess", "up", "up", "up", "up", "up", "up", "up", "up", "up", "up", "up", "up", "-", "guess"])
    harder = arcade_play(won, ["next"])
    won.arc_status == 2 and won.arc_score == 2020 and won.meta_tier == 2 and won.meta_debt == 0
    and Str.contains(won.message, "GRADE: S")
    and List.contains(lines(won), "Buttons: next | again | play | challenge | quiz | restart | quit | score | example | help | reset")
    and harder.arc_level == 1 and harder.arc_lives == 2 and harder.arc_tries == 3
    and restore(snapshot(won)) == won
}

# Button-only arcade loss (bare guess commits pick 1), grade F + easing.
expect {
    lost = arcade_play(init(0), List.concat(["play"], List.repeat("guess", 9)))
    eased = arcade_play(lost, ["next"])
    lost.arc_status == 3 and lost.arc_lives == 0 and lost.meta_tier == 0
    and Str.contains(lost.message, "GRADE: F")
    and !Str.contains(lost.message, "answer was")
    and eased.arc_status == 1 and eased.arc_lives == 4
    and restore(snapshot(lost)) == lost
}

# Button-only quiz win and loss; win escalates, loss eases.
expect {
    won = arcade_play(init(0), ["challenge", "hint", "3", "next", "2", "next", "1", "next", "4", "next", "3"])
    harder = arcade_play(won, ["next"])
    lost = arcade_play(init(0), ["challenge", "1", "next", "1", "next", "2"])
    won.game_round == 6 and won.game_score == 475 and won.meta_tier == 2 and won.meta_debt == 0
    and Str.contains(won.message, "GRADE: S")
    and harder.game_round == 1 and harder.game_lives == 2 and harder.game_seed == 2
    and lost.game_round == 6 and lost.game_lives == 0 and lost.meta_tier == 0
    and Str.contains(lost.message, "GRADE: F")
    and List.contains(lines(lost), "Buttons: next | play | challenge | quiz | restart | quit | score | example | help | reset")
}

# Junk is a loud ERROR with zero game change; command case canonicalises.
expect {
    started = arcade_play(init(0), ["PLAY"])
    moved = arcade_play(started, ["guess junk"])
    junk = arcade_play(started, ["frobnicate"])
    arity = arcade_play(started, ["+ junk"])
    zero = arcade_play(started, ["guess 0"])
    huge = arcade_play(started, ["guess 1000000"])
    capped_hint = arcade_play(started, ["hint", "hint"])
    started.arc_status == 1
    and !moved.ok and Str.starts_with(moved.message, "ERROR:") and moved.arc_level == 1 and moved.arc_tries == 3
    and !junk.ok and Str.starts_with(junk.message, "ERROR:") and Str.contains(junk.message, "paused") and junk.arc_level == 1 and junk.arc_score == 0
    and !arity.ok and arity.arc_pick == 1
    and !zero.ok and zero.arc_tries == 3
    and !huge.ok and huge.arc_tries == 3
    and !capped_hint.ok and capped_hint.arc_hints == 1 and capped_hint.meta_debt == 15
    and arcade_play(started, ["GUESS 4"]).arc_level == 2
}

# Quiz oracle pause: explainer/example/play/challenge cannot leak or reset.
expect {
    quiz = arcade_play(init(0), ["challenge 1"])
    oracle = arcade_play(quiz, ["cron 0 9 * * *"])
    example = update(quiz, 1, "example")
    swapped = arcade_play(quiz, ["play"])
    restarted = arcade_play(quiz, ["challenge 2"])
    wrong = arcade_play(quiz, ["1"])
    !oracle.ok and Str.starts_with(oracle.message, "ERROR:") and oracle.game_round == 1 and oracle.game_score == 0
    and !example.ok and example.game_round == 1
    and !swapped.ok and swapped.game_round == 1
    and !restarted.ok and restarted.game_seed == 1
    and Str.contains(wrong.message, "not revealed") and !Str.contains(wrong.message, "08:30")
    and List.contains(lines(wrong), "Buttons: next | score | quit | help | reset")
}

# Hint/abandon debt survives quit, reset and restore; next/again unearned.
expect {
    hinted = arcade_play(init(0), ["play", "hint"])
    quit = arcade_play(hinted, ["quit"])
    reset = update(quit, 1, "reset")
    restored = restore(snapshot(quit))
    quiz_hinted = arcade_play(init(0), ["challenge", "hint", "quit"])
    quiz_restart = arcade_play(quiz_hinted, ["challenge"])
    hinted.meta_debt == 15
    and quit.arc_status == 0 and quit.meta_debt == 25
    and reset.meta_debt == 25 and reset.arc_status == 0
    and restored == quit and restored.meta_debt == 25
    and quiz_hinted.meta_debt == 35 and quiz_hinted.game_round == 0
    and quiz_restart.game_score == -35
    and !arcade_play(init(0), ["next"]).ok
    and !arcade_play(init(0), ["again"]).ok
    and !arcade_play(hinted, ["next"]).ok
}

# Legacy snapshot byte-identical at default; forged game state is idled.
expect {
    forged_arc = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"cron-explain\",\"from\":\"unset\",\"tz_mins\":0,\"expr\":\"\",\"lines\":[],\"ok\":true,\"message\":\"x\",\"pinned\":false,\"ws_rev\":1,\"presets\":[],\"history\":[],\"arc_level\":8,\"arc_score\":100000,\"arc_lives\":3,\"arc_tries\":3,\"arc_status\":2,\"arc_hints\":0,\"arc_streak\":8,\"arc_pick\":1}")
    forged_quiz = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"cron-explain\",\"from\":\"unset\",\"tz_mins\":0,\"expr\":\"\",\"lines\":[],\"ok\":true,\"message\":\"x\",\"pinned\":false,\"ws_rev\":1,\"presets\":[],\"history\":[],\"game_seed\":1,\"game_round\":5,\"game_score\":500,\"game_streak\":5,\"game_lives\":3,\"game_answer\":1,\"game_hint\":0}")
    forged_level = restore("{\"schema\":\"id.workspace/v1\",\"v\":1,\"app_id\":\"cron-explain\",\"from\":\"unset\",\"tz_mins\":0,\"expr\":\"\",\"lines\":[],\"ok\":true,\"message\":\"x\",\"pinned\":false,\"ws_rev\":1,\"presets\":[],\"history\":[],\"arc_level\":1,\"arc_score\":2020,\"arc_lives\":3,\"arc_tries\":3,\"arc_status\":1,\"arc_hints\":0,\"arc_streak\":0,\"arc_pick\":1}")
    Str.starts_with(snapshot(init(0)), "cron-explain 1\n")
    and snapshot(fixture) == legacy_snapshot(fixture)
    and forged_arc.arc_status == 0 and forged_arc.arc_score == 0
    and forged_quiz.game_round == 0 and forged_quiz.game_score == 0
    and forged_level.arc_status == 0
}
