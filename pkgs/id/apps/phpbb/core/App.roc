import lib.Line
import lib.RocJson
import lib.Ui
import lib.RocText
import kit.Commands

## Forums & Bulletin Boards.
##
## Features:
## - Nested boards/sub-boards, topics, threaded replies capped at display depth <= 32.
## - Tombstone moderation (`hide`, `pin`, `lock`) with append-only audit log and
##   non-renumbering post numbers (#13096).
## - Polls with multi-option vote tallying.
## - Data-only theme validation (rejecting executable HTML/script payloads).
## - `app_result` stream compatibility (`score`, `completion`, `match`).
## - Native Semantic JSON v1 (`Ui.render_json`) and escape-free `roc-stdio` CLI.
## - Moderation Triage challenge (`challenge`): 6 escalating forum-moderation
##   rounds, 3 lives, decaying points + streak bonus, paid hints, WIN/LOSE
##   grade, and `next` banking into a harder shuffled set. On-screen button
##   row is declared in the view while a challenge is running or finished.

Board : {
    id : Str,
    name : Str,
    parent : Str,
}

Topic : {
    id : Str,
    board : Str,
    author : Str,
    title : Str,
    body : Str,
    pinned : Bool,
    locked : Bool,
    post_seq : U64,
}

Post : {
    id : Str,
    topic_id : Str,
    post_number : U64,
    parent_ref : Str,
    depth : U64,
    author : Str,
    body : Str,
    hidden : Bool,
}

PollOption : {
    label : Str,
    votes : U64,
}

Poll : {
    id : Str,
    topic_id : Str,
    question : Str,
    options : List(PollOption),
}

ModAudit : {
    seq : U64,
    topic_id : Str,
    post_id : Str,
    action : Str,
    moderator : Str,
}

AppResultItem : {
    id : Str,
    app_id : Str,
    result_kind : Str,
    summary : Str,
    badge : Str,
}

ChallengeQuestion : {
    title : Str,
    scenario : Str,
    options : List(Str),
    correct : U64,
    hint : Str,
    explain : Str,
}

Model : {
    boards : List(Board),
    topics : List(Topic),
    posts : List(Post),
    polls : List(Poll),
    active_theme : Str,
    audit_log : List(ModAudit),
    app_results : List(AppResultItem),
    events : U64,
    last_participant : U64,
    last_payload : Str,
    outcome : Str,
    stdio_reply : Str,
    challenge_phase : Str,
    challenge_level : U64,
    challenge_round : U64,
    challenge_score : U64,
    challenge_banked : U64,
    challenge_lives : U64,
    challenge_tries : U64,
    challenge_streak : U64,
    challenge_hints : U64,
    challenge_hint_used : Bool,
    challenge_feedback : Str,
}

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
    stdio_program = { init: stdio_init, update: stdio_update, view: stdio_view }
}

init : U64 -> Model
init = |_seed| {
    boards: [{ id: "general", name: "General", parent: "" }],
    topics: [],
    posts: [],
    polls: [],
    active_theme: "default",
    audit_log: [],
    app_results: [],
    events: 0,
    last_participant: 0,
    last_payload: "",
    outcome: "init",
    stdio_reply: "READY Forums boards=1 theme=default",
    challenge_phase: "idle",
    challenge_level: 0,
    challenge_round: 0,
    challenge_score: 0,
    challenge_banked: 0,
    challenge_lives: 0,
    challenge_tries: 0,
    challenge_streak: 0,
    challenge_hints: 0,
    challenge_hint_used: Bool.False,
    challenge_feedback: "",
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

# --- WASM / World update ---------------------------------------------------

update : Model, U64, Str -> Model
update = |model, pid, ev| Commands.route_event(model, pid, ev, { json: apply_json_cmd, line: apply_line_cmd })

apply_json_cmd : Model, RocJson -> Model
apply_json_cmd = |model, doc| {
    kind = RocJson.get_string_or(doc, "kind", "")
    if kind == "challenge" {
        cmd = Line.parse_line(RocJson.get_string_or(doc, "command", "challenge"))
        challenge_cmd(model, normalize_verb(cmd.command), Line.arg(cmd, 0) ?? "")
    } else if model.challenge_phase != "idle" {
        with_feedback(model, "Blocked: forum changes are paused during Moderation Triage - quit to return to the tools.")
    } else if kind == "board" or kind == "CreateBoard" {
        id = RocJson.get_string_or(doc, "id", "")
        name = RocJson.get_string_or(doc, "name", "")
        parent = RocJson.get_string_or(doc, "parent", "")
        if id == "" {
            { ..model, outcome: "bad_args" }
        } else {
            b = { id: id, name: if name == "" { id } else { name }, parent: parent }
            { ..model, boards: List.append(model.boards, b), outcome: "board-created" }
        }
    } else if kind == "topic" or kind == "CreateTopic" {
        create_topic(
            model,
            RocJson.get_string_or(doc, "id", ""),
            RocJson.get_string_or(doc, "board", ""),
            RocJson.get_string_or(doc, "author", ""),
            RocJson.get_string_or(doc, "title", ""),
            RocJson.get_string_or(doc, "body", ""),
        )
    } else if kind == "post" or kind == "reply" or kind == "Reply" {
        add_post(
            model,
            RocJson.get_string_or(doc, "id", ""),
            RocJson.get_string_or(doc, "topic_id", ""),
            RocJson.get_string_or(doc, "parent_ref", ""),
            RocJson.get_string_or(doc, "author", ""),
            RocJson.get_string_or(doc, "body", ""),
        )
    } else if kind == "poll" or kind == "CreatePoll" {
        tid = RocJson.get_string_or(doc, "topic_id", "")
        q = RocJson.get_string_or(doc, "question", "")
        opts = List.map(RocJson.get_array_or(doc, "options", []), |v| { label: as_str_or_empty(v), votes: 0 })
        pid_str = "poll-${U64.to_str(List.len(model.polls) + 1)}"
        { ..model, polls: List.append(model.polls, { id: pid_str, topic_id: tid, question: q, options: opts }), outcome: "poll-created" }
    } else if kind == "vote" or kind == "Vote" {
        vote_poll(model, RocJson.get_string_or(doc, "poll_id", ""), RocJson.get_number_u64_or(doc, "option", 0))
    } else if kind == "moderate" or kind == "Moderate" {
        moderate(model, RocJson.get_string_or(doc, "topic_id", ""), RocJson.get_string_or(doc, "post_id", ""), RocJson.get_string_or(doc, "action", ""), RocJson.get_string_or(doc, "moderator", ""), RocJson.get_string_or(doc, "role", ""))
    } else if kind == "theme" or kind == "SetTheme" {
        set_theme(model, RocJson.get_string_or(doc, "name", ""), RocJson.get_string_or(doc, "tokens", ""))
    } else if kind == "app_result" {
        add_app_result(model, RocJson.get_string_or(doc, "id", ""), RocJson.get_string_or(doc, "app_id", ""), RocJson.get_string_or(doc, "result_kind", ""), RocJson.get_string_or(doc, "summary", ""), RocJson.get_bool_or(doc, "attested", Bool.False))
    } else {
        model
    }
}

stdio_update : Model, Str -> Model
stdio_update = |model, raw_line| {
    base = { ..model, events: model.events + 1, last_payload: raw_line }
    apply_line_cmd(base, raw_line)
}

stdio_view : Model -> Str
stdio_view = |model| Line.format_line(model.stdio_reply)

apply_line_cmd : Model, Str -> Model
apply_line_cmd = |model, raw_line| {
    cmd = Line.parse_line(raw_line)
    verb = normalize_verb(cmd.command)
    arg0 = Line.arg(cmd, 0) ?? ""
    if model.challenge_phase != "idle" {
        challenge_cmd(model, verb, arg0)
    } else if verb == "challenge" or verb == "play" or verb == "answer" or verb == "hint" or verb == "next" or verb == "reset" or parse_answer_number(verb) > 0 {
        challenge_cmd(model, verb, arg0)
    } else {
        apply_tool_cmd(model, cmd, verb)
    }
}

apply_tool_cmd = |model, cmd, verb| {
    match verb {
        "" => model
        "quit" => { ..model, outcome: "quit", stdio_reply: "BYE" }
        "board" => {
            id = Line.arg(cmd, 0) ?? ""
            parent = Line.arg(cmd, 1) ?? ""
            if id == "" {
                { ..model, stdio_reply: "ERR: usage board <id> [parent]" }
            } else {
                b = { id: id, name: id, parent: parent }
                { ..model, boards: List.append(model.boards, b), outcome: "board-created", stdio_reply: "BOARD_CREATED id=${id}" }
            }
        }
        "topic" => {
            rest = tail_after_first_space(cmd.raw)
            sp = RocText.split_first_word(rest)
            if sp.first == "" {
                { ..model, stdio_reply: "ERR: usage topic <board> <title>" }
            } else {
                m1 = create_topic(model, "", sp.first, "guest", sp.rest, sp.rest)
                { ..m1, stdio_reply: "TOPIC_CREATED count=${U64.to_str(List.len(m1.topics))}" }
            }
        }
        "reply" => {
            rest = tail_after_first_space(cmd.raw)
            sp = RocText.split_first_word(rest)
            if sp.first == "" or sp.rest == "" {
                { ..model, stdio_reply: "ERR: usage reply <topic_id> <body>" }
            } else {
                m1 = add_post(model, "", sp.first, "", "guest", sp.rest)
                { ..m1, stdio_reply: "POST_CREATED count=${U64.to_str(List.len(m1.posts))}" }
            }
        }
        "hide" => {
            tid = Line.arg(cmd, 0) ?? ""
            pid_str = Line.arg(cmd, 1) ?? ""
            m1 = moderate(model, tid, pid_str, "hide", "mod", "moderator")
            { ..m1, stdio_reply: "MODERATED action=hide outcome=${m1.outcome}" }
        }
        "theme" => {
            name = tail_after_first_space(cmd.raw)
            m1 = set_theme(model, name, name)
            { ..m1, stdio_reply: "THEME active=${m1.active_theme} outcome=${m1.outcome}" }
        }
        "list" => {
            vis = List.keep_if(model.posts, |p| !p.hidden)
            {
                ..model,
                stdio_reply: "FORUM boards=${U64.to_str(List.len(model.boards))} topics=${U64.to_str(List.len(model.topics))} visible_posts=${U64.to_str(List.len(vis))}",
            }
        }
        "help" => {
            ..model,
            stdio_reply: "COMMANDS: board <id> [parent] | topic <board> <title> | reply <topic_id> <body> | hide <topic_id> <post_id> | theme <name> | list | quit | challenge (Moderation Triage game: answer <1-4>, hint, next, reset) Buttons: [Challenge] [Help]",
        }
        _ => { ..model, stdio_reply: "ERR: unknown_command" }
    }
}

# --- Moderation Triage challenge -------------------------------------------
#
# Deterministic arcade mode over this app's own moderation rules (tombstone
# hide, pin, lock, data-only themes, non-renumbering post numbers): 6
# escalating rounds, 3 lives, points decay with wrong tries (100/60/30) plus
# a streak bonus, hints cost 20, `next` banks a won set into a harder
# shuffled set, and `quit`/`reset` returns to the forum tools untouched.
# Button labels parse verbatim: case and surrounding brackets are ignored,
# so [Challenge], Challenge and challenge are the same command.

normalize_verb : Str -> Str
normalize_verb = |s| {
    bytes = Str.to_utf8(lower_str(s))
    len = List.len(bytes)
    start = if len > 0 and RocText.byte_at(bytes, 0) == 91 { 1 } else { 0 }
    end = if len > start and RocText.byte_at(bytes, len - 1) == 93 { len - 1 } else { len }
    if end <= start {
        ""
    } else {
        RocText.text_of(List.sublist(bytes, { start: start, len: end - start }))
    }
}

lower_str : Str -> Str
lower_str = |s| RocText.text_of(List.map(Str.to_utf8(s), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

parse_answer_number : Str -> U64
parse_answer_number = |s| {
    t = normalize_verb(s)
    bytes = Str.to_utf8(t)
    if t == "one" {
        1
    } else if t == "two" {
        2
    } else if t == "three" {
        3
    } else if t == "four" {
        4
    } else if List.len(bytes) == 1 and RocText.byte_at(bytes, 0) == 49 {
        1
    } else if List.len(bytes) == 1 and RocText.byte_at(bytes, 0) == 50 {
        2
    } else if List.len(bytes) == 1 and RocText.byte_at(bytes, 0) == 51 {
        3
    } else if List.len(bytes) == 1 and RocText.byte_at(bytes, 0) == 52 {
        4
    } else if List.len(bytes) == 1 and RocText.byte_at(bytes, 0) >= 53 and RocText.byte_at(bytes, 0) <= 57 {
        9
    } else {
        0
    }
}

challenge_cmd : Model, Str, Str -> Model
challenge_cmd = |model, verb, arg0|
    if verb == "challenge" or verb == "play" {
        if model.challenge_phase == "active" {
            with_feedback(model, "Already triaging - finish this set, or quit to return to the forums.")
        } else {
            start_challenge(model, 1, 0, 0, "Moderation Triage: 6 escalating rounds, 3 lives. Pick the right forum move each round; wrong picks cost a life and decay the points (100/60/30 + streak bonus). Hint costs 20.")
        }
    } else if verb == "quit" or verb == "reset" {
        if model.challenge_phase == "idle" {
            { ..model, stdio_reply: "No challenge running - type challenge to play Moderation Triage. Buttons: [Challenge] [Help]" }
        } else {
            quit_challenge(model)
        }
    } else if verb == "help" {
        if model.challenge_phase == "idle" {
            { ..model, stdio_reply: "No challenge running - type challenge to play Moderation Triage. Buttons: [Challenge] [Help]" }
        } else {
            with_feedback(model, "Controls: answer 1-4 (or tap [1] [2] [3] [4]), hint costs 20, next banks a finished set into a harder one, quit/reset returns to the forums with tool state preserved.")
        }
    } else if verb == "hint" {
        hint_challenge(model)
    } else if verb == "next" {
        next_challenge(model)
    } else if verb == "answer" or parse_answer_number(verb) > 0 {
        n = if verb == "answer" { parse_answer_number(arg0) } else { parse_answer_number(verb) }
        answer_challenge(model, n)
    } else if model.challenge_phase == "idle" {
        { ..model, stdio_reply: "ERR: unknown_command" }
    } else {
        with_feedback(model, "Blocked: '${verb}' is paused during Moderation Triage - use answer 1-4, hint, next, help, or quit to return to the forum tools.")
    }

with_feedback : Model, Str -> Model
with_feedback = |model, msg| {
    m = { ..model, challenge_feedback: msg }
    { ..m, stdio_reply: challenge_reply(m) }
}

start_challenge : Model, U64, U64, U64, Str -> Model
start_challenge = |model, level, score, banked, feedback| {
    m = {
        ..model,
        challenge_phase: "active",
        challenge_level: level,
        challenge_round: 1,
        challenge_score: score,
        challenge_banked: banked,
        challenge_lives: 3,
        challenge_tries: 0,
        challenge_streak: 0,
        challenge_hints: 0,
        challenge_hint_used: Bool.False,
        challenge_feedback: feedback,
        outcome: "challenge-started",
    }
    { ..m, stdio_reply: challenge_reply(m) }
}

quit_challenge : Model -> Model
quit_challenge = |model| {
    level = model.challenge_level
    score = model.challenge_score
    boards = List.len(model.boards)
    topics = List.len(model.topics)
    {
        ..model,
        challenge_phase: "idle",
        challenge_level: 0,
        challenge_round: 0,
        challenge_score: 0,
        challenge_banked: 0,
        challenge_lives: 0,
        challenge_tries: 0,
        challenge_streak: 0,
        challenge_hints: 0,
        challenge_hint_used: Bool.False,
        challenge_feedback: "",
        outcome: "challenge-quit",
        stdio_reply: "CHALLENGE QUIT level=${U64.to_str(level)} score=${U64.to_str(score)} set aside - forum tool state preserved (boards=${U64.to_str(boards)} topics=${U64.to_str(topics)}). Buttons: [Challenge] [Help]",
    }
}

hint_challenge : Model -> Model
hint_challenge = |model|
    if model.challenge_phase == "idle" {
        { ..model, stdio_reply: "No challenge running - type challenge to play Moderation Triage. Buttons: [Challenge] [Help]" }
    } else if model.challenge_phase != "active" {
        with_feedback(model, "Set finished - next for a harder set, challenge to restart, or quit for the forums.")
    } else if model.challenge_hint_used {
        with_feedback(model, "Hint already bought this round - no extra charge.")
    } else {
        q = challenge_question(model.challenge_round)
        cost = if model.challenge_score >= 20 { 20 } else { model.challenge_score }
        m = {
            ..model,
            challenge_score: model.challenge_score - cost,
            challenge_hints: model.challenge_hints + 1,
            challenge_hint_used: Bool.True,
            challenge_feedback: "HINT (-${U64.to_str(cost)}): ${q.hint}",
            outcome: "challenge-hint",
        }
        { ..m, stdio_reply: challenge_reply(m) }
    }

next_challenge : Model -> Model
next_challenge = |model|
    if model.challenge_phase == "idle" {
        { ..model, stdio_reply: "No challenge running - type challenge to play Moderation Triage. Buttons: [Challenge] [Help]" }
    } else if model.challenge_phase == "active" {
        with_feedback(model, "Finish this set first - next banks a WIN into a harder set, or retries a LOSE from the banked score.")
    } else if model.challenge_phase == "won" {
        start_challenge(model, model.challenge_level + 1, model.challenge_score, model.challenge_score, "Banked ${U64.to_str(model.challenge_score)} - harder set: options reshuffled, a twist added, +25 points per round per level.")
    } else {
        start_challenge(model, model.challenge_level, model.challenge_banked, model.challenge_banked, "Retrying this level from the banked score ${U64.to_str(model.challenge_banked)} - 3 fresh lives.")
    }

answer_challenge : Model, U64 -> Model
answer_challenge = |model, n|
    if model.challenge_phase == "idle" {
        { ..model, stdio_reply: "No challenge running - type challenge to play Moderation Triage. Buttons: [Challenge] [Help]" }
    } else if model.challenge_phase != "active" {
        with_feedback(model, "Set finished - next for a harder set, challenge to restart, or quit for the forums.")
    } else if n < 1 or n > 4 {
        with_feedback(model, "Invalid answer - pick 1, 2, 3 or 4 (no life lost).")
    } else {
        q = challenge_question(model.challenge_round)
        if n == correct_display_number(model, q) {
            base = if model.challenge_tries == 0 { 100 } else if model.challenge_tries == 1 { 60 } else { 30 }
            level_bonus = if model.challenge_level > 1 { (model.challenge_level - 1) * 25 } else { 0 }
            points = base + model.challenge_streak * 10 + level_bonus
            new_score = model.challenge_score + points
            if model.challenge_round >= 6 {
                grade = grade_str(model)
                next_level = model.challenge_level + 1
                m = {
                    ..model,
                    challenge_phase: "won",
                    challenge_score: new_score,
                    challenge_streak: model.challenge_streak + 1,
                    challenge_tries: 0,
                    challenge_hint_used: Bool.False,
                    challenge_feedback: "CORRECT +${U64.to_str(points)}! ${q.explain} WIN grade ${grade} - final score ${U64.to_str(new_score)}. Next banks into harder level ${U64.to_str(next_level)}; challenge restarts; quit returns to the forums.",
                    outcome: "challenge-won",
                }
                { ..m, stdio_reply: challenge_reply(m) }
            } else {
                m = {
                    ..model,
                    challenge_round: model.challenge_round + 1,
                    challenge_score: new_score,
                    challenge_streak: model.challenge_streak + 1,
                    challenge_tries: 0,
                    challenge_hint_used: Bool.False,
                    challenge_feedback: "CORRECT +${U64.to_str(points)}! ${q.explain}",
                    outcome: "challenge-correct",
                }
                { ..m, stdio_reply: challenge_reply(m) }
            }
        } else {
            lives_left = if model.challenge_lives > 0 { model.challenge_lives - 1 } else { 0 }
            correct_n = correct_display_number(model, q)
            correct_text = displayed_option(q, challenge_shift(model), correct_n - 1)
            if lives_left == 0 {
                m = {
                    ..model,
                    challenge_phase: "lost",
                    challenge_lives: 0,
                    challenge_streak: 0,
                    challenge_tries: model.challenge_tries + 1,
                    challenge_feedback: "WRONG - correct was ${U64.to_str(correct_n)}) ${correct_text}. ${q.explain} LOSE grade F - score ${U64.to_str(model.challenge_score)}. Next retries this level from banked ${U64.to_str(model.challenge_banked)}; challenge restarts; quit returns to the forums.",
                    outcome: "challenge-lost",
                }
                { ..m, stdio_reply: challenge_reply(m) }
            } else {
                danger = if lives_left == 1 { "DANGER: 1 life left! " } else { "" }
                m = {
                    ..model,
                    challenge_lives: lives_left,
                    challenge_streak: 0,
                    challenge_tries: model.challenge_tries + 1,
                    challenge_feedback: "WRONG - ${danger}lives left ${U64.to_str(lives_left)}, points for this round decay. Hint costs 20.",
                    outcome: "challenge-wrong",
                }
                { ..m, stdio_reply: challenge_reply(m) }
            }
        }
    }

grade_str : Model -> Str
grade_str = |model|
    if model.challenge_lives >= 3 and model.challenge_hints == 0 {
        "S"
    } else if model.challenge_lives >= 3 {
        "A"
    } else if model.challenge_lives == 2 {
        "B"
    } else {
        "C"
    }

challenge_reply : Model -> Str
challenge_reply = |model|
    if model.challenge_feedback == "" {
        "${challenge_hud(model)} | ${challenge_prompt(model)}"
    } else {
        "${model.challenge_feedback} | ${challenge_hud(model)} | ${challenge_prompt(model)}"
    }

challenge_hud : Model -> Str
challenge_hud = |model| {
    danger = if model.challenge_phase == "active" and model.challenge_lives == 1 { " DANGER: 1 life left!" } else { "" }
    "CHALLENGE level=${U64.to_str(model.challenge_level)} round=${U64.to_str(model.challenge_round)}/6 score=${U64.to_str(model.challenge_score)} lives=${U64.to_str(model.challenge_lives)} streak=${U64.to_str(model.challenge_streak)}${danger}"
}

challenge_prompt : Model -> Str
challenge_prompt = |model|
    if model.challenge_phase == "active" {
        q = challenge_question(model.challenge_round)
        shift = challenge_shift(model)
        o1 = displayed_option(q, shift, 0)
        o2 = displayed_option(q, shift, 1)
        o3 = displayed_option(q, shift, 2)
        o4 = displayed_option(q, shift, 3)
        twist = if model.challenge_level >= 3 {
            " Twist: regulars are shouting and quoting each other."
        } else if model.challenge_level == 2 {
            " Twist: the poster is a long-time regular."
        } else {
            ""
        }
        "Round ${U64.to_str(model.challenge_round)}/6 ${q.title}: ${q.scenario}${twist} Options: 1) ${o1} 2) ${o2} 3) ${o3} 4) ${o4} Buttons: [1] [2] [3] [4] [Hint] [Next] [Quit] [Help]"
    } else if model.challenge_phase == "won" {
        "WIN grade ${grade_str(model)} score=${U64.to_str(model.challenge_score)} Buttons: [Next] [Challenge] [Quit] [Help]"
    } else if model.challenge_phase == "lost" {
        "LOSE grade F score=${U64.to_str(model.challenge_score)} Buttons: [Next] [Challenge] [Quit] [Help]"
    } else {
        "Buttons: [Challenge] [Help]"
    }

challenge_shift : Model -> U64
challenge_shift = |model| mod4(model.challenge_level + model.challenge_round)

mod4 : U64 -> U64
mod4 = |n| if n >= 4 { mod4(n - 4) } else { n }

displayed_option : ChallengeQuestion, U64, U64 -> Str
displayed_option = |q, shift, pos| {
    idx = pos + shift
    wrapped = if idx >= 4 { idx - 4 } else { idx }
    match List.get(q.options, wrapped) {
        Ok(s) => s
        Err(_) => ""
    }
}

correct_display_number : Model, ChallengeQuestion -> U64
correct_display_number = |model, q| {
    shift = challenge_shift(model)
    if q.correct >= shift {
        q.correct - shift + 1
    } else {
        q.correct + 4 - shift + 1
    }
}

challenge_question : U64 -> ChallengeQuestion
challenge_question = |round|
    match round {
        1 => {
            title: "Spam flood",
            scenario: "A new account drops the same crypto link in 12 replies. What is the phpBB move?",
            options: ["Pin the topic", "Hide the posts (tombstone, audit-logged)", "Lock the whole board", "Apply it as a theme"],
            correct: 1,
            hint: "Tombstone moderation hides without renumbering.",
            explain: "Hidden posts keep their numbers and the audit log records the hide.",
        }
        2 => {
            title: "The answer everyone needs",
            scenario: "One topic solves the question asked every week. Make it easy to find without stopping discussion.",
            options: ["Hide the topic", "Lock the topic", "Pin the topic", "Delete the board"],
            correct: 2,
            hint: "Pinning floats a topic; locking would stop replies.",
            explain: "A pinned topic stays on top and stays open.",
        }
        3 => {
            title: "Flame war",
            scenario: "A thread has derailed into insults and every new reply escalates it.",
            options: ["Pin the topic", "Hide every post in the forum", "Lock the topic", "Start a poll about it"],
            correct: 2,
            hint: "Locked topics reject new posts.",
            explain: "Locking freezes the thread in place instead of erasing it.",
        }
        4 => {
            title: "Polite criticism",
            scenario: "A member politely criticises a moderator decision and breaks no rule. The mod team wants it gone.",
            options: ["Hide the post", "Leave it visible", "Lock the topic", "Pin it as a warning"],
            correct: 1,
            hint: "Moderation is for rule breaks, not disagreement.",
            explain: "No rule break means no tombstone; the audit log is not a silencer.",
        }
        5 => {
            title: "Executable theme",
            scenario: "A submitted theme token contains a script tag and a javascript: link.",
            options: ["Apply the theme", "Refuse the executable theme", "Pin the theme", "Hide the newest post"],
            correct: 1,
            hint: "Themes here are data-only.",
            explain: "Theme validation rejects executable HTML and script payloads.",
        }
        _ => {
            title: "Tombstone arithmetic",
            scenario: "Posts #1, #2 and #3 exist. Post #2 is hidden. What number does the third post keep?",
            options: ["#1", "#2", "#3", "#4"],
            correct: 2,
            hint: "Hiding never renumbers the survivors.",
            explain: "The third post stays #3; the gap is the tombstone.",
        }
    }

# --- Domain operations -----------------------------------------------------

create_topic : Model, Str, Str, Str, Str, Str -> Model
create_topic = |model, raw_id, board, author, title, body| {
    tid = if raw_id == "" { "t${U64.to_str(List.len(model.topics) + 1)}" } else { raw_id }
    t = {
        id: tid,
        board: if board == "" { "general" } else { board },
        author: if author == "" { "anon" } else { author },
        title: if title == "" { "Untitled" } else { title },
        body: body,
        pinned: Bool.False,
        locked: Bool.False,
        post_seq: 0,
    }
    { ..model, topics: List.append(model.topics, t), outcome: "topic-created" }
}

add_post : Model, Str, Str, Str, Str, Str -> Model
add_post = |model, raw_id, topic_id, parent_ref, author, body| {
    match List.find_first(model.topics, |t| t.id == topic_id) {
        Err(_) => { ..model, outcome: "not-found" }
        Ok(topic) =>
            if topic.locked {
                { ..model, outcome: "topic-locked" }
            } else {
                next_num = topic.post_seq + 1
                pid_str = if raw_id == "" { "p-${topic_id}-${U64.to_str(next_num)}" } else { raw_id }
                raw_depth = if parent_ref == "" {
                    0
                } else match List.find_first(model.posts, |p| p.id == parent_ref) {
                    Ok(par) => par.depth + 1
                    Err(_) => 1
                }
                clamped_depth = if raw_depth > 32 { 32 } else { raw_depth }
                post = {
                    id: pid_str,
                    topic_id: topic_id,
                    post_number: next_num,
                    parent_ref: parent_ref,
                    depth: clamped_depth,
                    author: if author == "" { "anon" } else { author },
                    body: body,
                    hidden: Bool.False,
                }
                next_topics = List.map(model.topics, |t| if t.id == topic_id { { ..t, post_seq: next_num } } else { t })
                { ..model, topics: next_topics, posts: List.append(model.posts, post), outcome: "posted" }
            }
    }
}

vote_poll : Model, Str, U64 -> Model
vote_poll = |model, poll_id, opt_idx| {
    polls = List.map(model.polls, |p| {
        if p.id == poll_id {
            opts = List.map_with_index(p.options, |o, i| if i == opt_idx { { ..o, votes: o.votes + 1 } } else { o })
            { ..p, options: opts }
        } else {
            p
        }
    })
    { ..model, polls: polls, outcome: "voted" }
}

moderate : Model, Str, Str, Str, Str, Str -> Model
moderate = |model, topic_id, post_id, action, moderator, role| {
    if role != "moderator" and role != "admin" {
        { ..model, outcome: "cap_denied" }
    } else {
        next_topics = List.map(model.topics, |t| {
            if t.id == topic_id {
                if action == "pin" {
                    { ..t, pinned: Bool.True }
                } else if action == "lock" {
                    { ..t, locked: Bool.True }
                } else {
                    t
                }
            } else {
                t
            }
        })
        # Tombstone hide preserves original post_number on all remaining posts!
        next_posts = if action == "hide" and post_id != "" {
            List.map(model.posts, |p| if p.id == post_id { { ..p, hidden: Bool.True } } else { p })
        } else {
            model.posts
        }
        entry = {
            seq: List.len(model.audit_log) + 1,
            topic_id: topic_id,
            post_id: post_id,
            action: action,
            moderator: moderator,
        }
        {
            ..model,
            topics: next_topics,
            posts: next_posts,
            audit_log: List.append(model.audit_log, entry),
            outcome: "moderated",
        }
    }
}

set_theme : Model, Str, Str -> Model
set_theme = |model, name, tokens| {
    unsafe = Str.contains(name, "<script")
        or Str.contains(tokens, "<script")
        or Str.contains(tokens, "javascript:")
        or Str.contains(name, "javascript:")
    if unsafe or name == "" {
        { ..model, outcome: "refused-executable-theme" }
    } else {
        { ..model, active_theme: name, outcome: "theme-applied" }
    }
}

add_app_result : Model, Str, Str, Str, Str, Bool -> Model
add_app_result = |model, id, app_id, rkind, summary, attested| {
    valid_kind = rkind == "score" or rkind == "completion" or rkind == "match"
    if !valid_kind {
        { ..model, outcome: "bad_args" }
    } else {
        rid = if id == "" { "ar-${U64.to_str(List.len(model.app_results) + 1)}" } else { id }
        badge = if attested { "verified" } else { "unattested" }
        item = { id: rid, app_id: app_id, result_kind: rkind, summary: summary, badge: badge }
        { ..model, app_results: List.append(model.app_results, item), outcome: "app-result-posted" }
    }
}

# --- Semantic UI view ------------------------------------------------------

view : Model -> Str
view = |model| {
    board_links = List.map(model.boards, |b| Ui.link("/phpbb/board/${b.id}", b.name))
    header = Ui.row([Ui.header_cell("ID"), Ui.header_cell("Board"), Ui.header_cell("Title"), Ui.header_cell("Posts"), Ui.header_cell("Pinned")])
    topic_rows = List.map(model.topics, |t| Ui.row([
        Ui.data_cell(t.id),
        Ui.data_cell(t.board),
        Ui.data_cell(t.title),
        Ui.data_cell(U64.to_str(t.post_seq)),
        Ui.data_cell(if t.pinned { "yes" } else { "no" }),
    ]))
    vis_posts = List.keep_if(model.posts, |p| !p.hidden)
    post_items = if List.is_empty(vis_posts) {
        [Ui.item_text("(no replies yet)")]
    } else {
        List.map(vis_posts, |p| Ui.item_text("#${U64.to_str(p.post_number)} [d=${U64.to_str(p.depth)}] ${p.author}: ${p.body}"))
    }
    challenge_sections = if model.challenge_phase == "idle" {
        []
    } else {
        [Ui.section("Moderation Triage", [Ui.list("unordered", [
            Ui.item_text(challenge_hud(model)),
            Ui.item_text(model.challenge_feedback),
            Ui.item_text(challenge_prompt(model)),
        ])])]
    }
    doc = Ui.doc(
        "Forums",
        Ui.document([
            Ui.page("Forums", List.concat([
                Ui.nav("Boards", board_links),
                Ui.section("Topics", [Ui.table("Topics", List.concat([header], topic_rows))]),
                Ui.section("Recent Replies", [Ui.list("unordered", post_items)]),
            ], List.concat(challenge_sections, [
                Ui.form("create_topic", [
                    Ui.field("text", "Title", "title", ""),
                    Ui.field("text", "Body", "body", ""),
                    Ui.button("post_topic", "Post Topic"),
                ]),
                Ui.status_bar_text(
                    "Forums",
                    "theme=${model.active_theme} boards=${U64.to_str(List.len(model.boards))} topics=${U64.to_str(List.len(model.topics))} audit=${U64.to_str(List.len(model.audit_log))} challenge: type 'challenge' to play Moderation Triage",
                ),
            ]))),
        ]),
        [Ui.action("post", "create_topic", "Post Topic")],
    )
    Ui.render_json(doc)
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

# --- Records, Wants, Snapshot / Restore ------------------------------------

wants : Model -> Str
wants = |_model| "{\"v\":1,\"subscribe\":[\"boards\"],\"requests\":[]}"

records : Model -> Str
records = |model| {
    vis_posts = List.keep_if(model.posts, |p| !p.hidden)
    b_j = Str.join_with(List.map(model.boards, encode_board), ",")
    t_j = Str.join_with(List.map(model.topics, encode_topic), ",")
    p_j = Str.join_with(List.map(vis_posts, encode_post), ",")
    a_j = Str.join_with(List.map(model.audit_log, encode_audit), ",")
    ar_j = Str.join_with(List.map(model.app_results, encode_app_result), ",")
    "{\"app_id\":\"phpbb\",\"events\":${U64.to_str(model.events)},\"last_participant\":${U64.to_str(model.last_participant)},\"last_payload\":${Line.json_quote(model.last_payload)},\"active_theme\":${Line.json_quote(model.active_theme)},\"outcome\":${Line.json_quote(model.outcome)},\"boards\":[${b_j}],\"topics\":[${t_j}],\"posts\":[${p_j}],\"audit_log\":[${a_j}],\"app_results\":[${ar_j}]}"
}

encode_board : Board -> Str
encode_board = |b| "{\"id\":${Line.json_quote(b.id)},\"name\":${Line.json_quote(b.name)},\"parent\":${Line.json_quote(b.parent)}}"

encode_topic : Topic -> Str
encode_topic = |t| "{\"id\":${Line.json_quote(t.id)},\"board\":${Line.json_quote(t.board)},\"author\":${Line.json_quote(t.author)},\"title\":${Line.json_quote(t.title)},\"body\":${Line.json_quote(t.body)},\"pinned\":${bool_str(t.pinned)},\"locked\":${bool_str(t.locked)},\"post_seq\":${U64.to_str(t.post_seq)}}"

encode_post : Post -> Str
encode_post = |p| "{\"id\":${Line.json_quote(p.id)},\"topic_id\":${Line.json_quote(p.topic_id)},\"post_number\":${U64.to_str(p.post_number)},\"parent_ref\":${Line.json_quote(p.parent_ref)},\"display_depth\":${U64.to_str(p.depth)},\"author\":${Line.json_quote(p.author)},\"body\":${Line.json_quote(p.body)},\"hidden\":${bool_str(p.hidden)}}"

encode_audit : ModAudit -> Str
encode_audit = |a| "{\"seq\":${U64.to_str(a.seq)},\"topic_id\":${Line.json_quote(a.topic_id)},\"post_id\":${Line.json_quote(a.post_id)},\"action\":${Line.json_quote(a.action)},\"moderator\":${Line.json_quote(a.moderator)}}"

encode_app_result : AppResultItem -> Str
encode_app_result = |r| "{\"id\":${Line.json_quote(r.id)},\"app_id\":${Line.json_quote(r.app_id)},\"result_kind\":${Line.json_quote(r.result_kind)},\"summary\":${Line.json_quote(r.summary)},\"badge\":${Line.json_quote(r.badge)}}"

snapshot : Model -> Str
snapshot = |model| {
    b_j = Str.join_with(List.map(model.boards, encode_board), ",")
    t_j = Str.join_with(List.map(model.topics, encode_topic), ",")
    p_j = Str.join_with(List.map(model.posts, encode_post), ",")
    a_j = Str.join_with(List.map(model.audit_log, encode_audit), ",")
    ar_j = Str.join_with(List.map(model.app_results, encode_app_result), ",")
    # Additive only: an idle challenge adds nothing, so legacy snapshots and
    # idle snapshot/restore round-trips stay byte-identical.
    c_j = if model.challenge_phase == "idle" {
        ""
    } else {
        ",\"challenge_phase\":${Line.json_quote(model.challenge_phase)},\"challenge_level\":${U64.to_str(model.challenge_level)},\"challenge_round\":${U64.to_str(model.challenge_round)},\"challenge_score\":${U64.to_str(model.challenge_score)},\"challenge_banked\":${U64.to_str(model.challenge_banked)},\"challenge_lives\":${U64.to_str(model.challenge_lives)},\"challenge_tries\":${U64.to_str(model.challenge_tries)},\"challenge_streak\":${U64.to_str(model.challenge_streak)},\"challenge_hints\":${U64.to_str(model.challenge_hints)},\"challenge_hint_used\":${bool_str(model.challenge_hint_used)},\"challenge_feedback\":${Line.json_quote(model.challenge_feedback)}"
    }
    "{\"v\":\"BB1\",\"events\":${U64.to_str(model.events)},\"lp\":${U64.to_str(model.last_participant)},\"pl\":${Line.json_quote(model.last_payload)},\"theme\":${Line.json_quote(model.active_theme)},\"outcome\":${Line.json_quote(model.outcome)},\"boards\":[${b_j}],\"topics\":[${t_j}],\"posts\":[${p_j}],\"audit_log\":[${a_j}],\"app_results\":[${ar_j}]${c_j}}"
}

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) =>
        if RocJson.get_string_or(doc, "v", "") != "BB1" {
            init(0)
        } else {
            boards = List.map(RocJson.get_array_or(doc, "boards", []), |i| { id: RocJson.get_string_or(i, "id", ""), name: RocJson.get_string_or(i, "name", ""), parent: RocJson.get_string_or(i, "parent", "") })
            topics = List.map(RocJson.get_array_or(doc, "topics", []), |i| {
                id: RocJson.get_string_or(i, "id", ""),
                board: RocJson.get_string_or(i, "board", ""),
                author: RocJson.get_string_or(i, "author", ""),
                title: RocJson.get_string_or(i, "title", ""),
                body: RocJson.get_string_or(i, "body", ""),
                pinned: RocJson.get_bool_or(i, "pinned", Bool.False),
                locked: RocJson.get_bool_or(i, "locked", Bool.False),
                post_seq: RocJson.get_number_u64_or(i, "post_seq", 0),
            })
            posts = List.map(RocJson.get_array_or(doc, "posts", []), |i| {
                id: RocJson.get_string_or(i, "id", ""),
                topic_id: RocJson.get_string_or(i, "topic_id", ""),
                post_number: RocJson.get_number_u64_or(i, "post_number", 0),
                parent_ref: RocJson.get_string_or(i, "parent_ref", ""),
                depth: RocJson.get_number_u64_or(i, "display_depth", 0),
                author: RocJson.get_string_or(i, "author", ""),
                body: RocJson.get_string_or(i, "body", ""),
                hidden: RocJson.get_bool_or(i, "hidden", Bool.False),
            })
            audits = List.map(RocJson.get_array_or(doc, "audit_log", []), |i| {
                seq: RocJson.get_number_u64_or(i, "seq", 0),
                topic_id: RocJson.get_string_or(i, "topic_id", ""),
                post_id: RocJson.get_string_or(i, "post_id", ""),
                action: RocJson.get_string_or(i, "action", ""),
                moderator: RocJson.get_string_or(i, "moderator", ""),
            })
            ars = List.map(RocJson.get_array_or(doc, "app_results", []), |i| {
                id: RocJson.get_string_or(i, "id", ""),
                app_id: RocJson.get_string_or(i, "app_id", ""),
                result_kind: RocJson.get_string_or(i, "result_kind", ""),
                summary: RocJson.get_string_or(i, "summary", ""),
                badge: RocJson.get_string_or(i, "badge", ""),
            })
            c_phase_raw = RocJson.get_string_or(doc, "challenge_phase", "idle")
            c_phase = if c_phase_raw == "active" or c_phase_raw == "won" or c_phase_raw == "lost" { c_phase_raw } else { "idle" }
            c_level_raw = RocJson.get_number_u64_or(doc, "challenge_level", 0)
            c_round_raw = RocJson.get_number_u64_or(doc, "challenge_round", 0)
            c_lives_raw = RocJson.get_number_u64_or(doc, "challenge_lives", 0)
            {
                boards: if List.is_empty(boards) { init(0).boards } else { boards },
                topics: topics,
                posts: posts,
                polls: [],
                active_theme: RocJson.get_string_or(doc, "theme", ""),
                audit_log: audits,
                app_results: ars,
                events: RocJson.get_number_u64_or(doc, "events", 0),
                last_participant: RocJson.get_number_u64_or(doc, "lp", 0),
                last_payload: RocJson.get_string_or(doc, "pl", ""),
                outcome: RocJson.get_string_or(doc, "outcome", ""),
                stdio_reply: "READY Forums",
                challenge_phase: c_phase,
                challenge_level: if c_phase == "idle" { 0 } else if c_level_raw == 0 { 1 } else { c_level_raw },
                challenge_round: if c_phase == "idle" { 0 } else if c_round_raw == 0 { 1 } else if c_round_raw > 6 { 6 } else { c_round_raw },
                challenge_score: if c_phase == "idle" { 0 } else { RocJson.get_number_u64_or(doc, "challenge_score", 0) },
                challenge_banked: if c_phase == "idle" { 0 } else { RocJson.get_number_u64_or(doc, "challenge_banked", 0) },
                challenge_lives: if c_phase == "idle" { 0 } else if c_lives_raw > 3 { 3 } else { c_lives_raw },
                challenge_tries: if c_phase == "idle" { 0 } else { RocJson.get_number_u64_or(doc, "challenge_tries", 0) },
                challenge_streak: if c_phase == "idle" { 0 } else { RocJson.get_number_u64_or(doc, "challenge_streak", 0) },
                challenge_hints: if c_phase == "idle" { 0 } else { RocJson.get_number_u64_or(doc, "challenge_hints", 0) },
                challenge_hint_used: if c_phase == "idle" { Bool.False } else { RocJson.get_bool_or(doc, "challenge_hint_used", Bool.False) },
                challenge_feedback: if c_phase == "idle" { "" } else { RocJson.get_string_or(doc, "challenge_feedback", "") },
            }
        }
}

# --- Shared helpers --------------------------------------------------------

bool_str : Bool -> Str
bool_str = |b| if b { "true" } else { "false" }

as_str_or_empty : RocJson -> Str
as_str_or_empty = |val| match RocJson.as_string(val) {
    Ok(s) => s
    Err(_) => ""
}

tail_after_first_space : Str -> Str
tail_after_first_space = |s| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    i0 = skip_spaces(bytes, 0, len)
    i1 = skip_non_spaces(bytes, i0, len)
    i2 = skip_spaces(bytes, i1, len)
    if i2 >= len { "" } else { RocText.text_of(List.sublist(bytes, { start: i2, len: len - i2 })) }
}

skip_spaces : List(U8), U64, U64 -> U64
skip_spaces = |bytes, idx, len|
    if idx >= len { len } else if RocText.byte_at(bytes, idx) == 32 { skip_spaces(bytes, idx + 1, len) } else { idx }

skip_non_spaces : List(U8), U64, U64 -> U64
skip_non_spaces = |bytes, idx, len|
    if idx >= len { len } else if RocText.byte_at(bytes, idx) != 32 { skip_non_spaces(bytes, idx + 1, len) } else { idx }

# --- Expect tests ----------------------------------------------------------

expect {
    m0 = update(init(1), 1, "{\"kind\":\"topic\",\"id\":\"top-1\",\"board\":\"general\",\"author\":\"alice\",\"title\":\"Hello\",\"body\":\"Root\"}")
    m1 = update(m0, 1, "{\"kind\":\"post\",\"id\":\"p1\",\"topic_id\":\"top-1\",\"author\":\"a\",\"body\":\"one\"}")
    m2 = update(m1, 1, "{\"kind\":\"post\",\"id\":\"p2\",\"topic_id\":\"top-1\",\"author\":\"b\",\"body\":\"two\"}")
    m3 = update(m2, 1, "{\"kind\":\"post\",\"id\":\"p3\",\"topic_id\":\"top-1\",\"author\":\"c\",\"body\":\"three\"}")
    m4 = update(m3, 1, "{\"kind\":\"moderate\",\"topic_id\":\"top-1\",\"post_id\":\"p2\",\"action\":\"hide\",\"moderator\":\"mod\",\"role\":\"moderator\"}")
    vis = List.keep_if(m4.posts, |p| !p.hidden)
    p3_num = match List.get(vis, 1) {
        Ok(p) => p.post_number
        Err(_) => 0
    }
    List.len(vis) == 2 and p3_num == 3 and List.len(m4.audit_log) == 1
}

expect {
    m1 = update(init(1), 1, "{\"kind\":\"theme\",\"name\":\"evil\",\"tokens\":\"<script>alert(1)</script>\"}")
    m2 = update(init(1), 1, "{\"kind\":\"theme\",\"name\":\"solarized\",\"tokens\":\"bg:#002b36\"}")
    m1.outcome == "refused-executable-theme" and m1.active_theme == "default" and m2.active_theme == "solarized"
}

expect {
    m1 = update(init(1), 1, "{\"kind\":\"app_result\",\"app_id\":\"chess\",\"result_kind\":\"match\",\"summary\":\"win\",\"attested\":true}")
    restored = restore(snapshot(m1))
    List.len(restored.app_results) == 1 and restore("bad").events == 0
}

# Moderation Triage: perfect run wins with streak-bonus score and grade S.
# Level-1 correct display positions are 4, 4, 3, 1, 4, 4 (options rotate).
expect {
    m0 = stdio_update(init(1), "challenge")
    m1 = stdio_update(m0, "answer 4")
    m2 = stdio_update(m1, "4")
    m3 = stdio_update(m2, "answer 3")
    m4 = stdio_update(m3, "1")
    m5 = stdio_update(m4, "answer 4")
    m6 = stdio_update(m5, "answer 4")
    m0.challenge_phase == "active" and Str.contains(m0.stdio_reply, "Buttons: [1] [2] [3] [4] [Hint] [Next] [Quit] [Help]")
        and m6.challenge_phase == "won" and m6.challenge_score == 750 and m6.challenge_lives == 3
        and Str.contains(m6.stdio_reply, "WIN grade S") and Str.contains(view(m6), "[Next]")
}

# Three wrong picks lose all lives: DANGER at 1 life, LOSE grade F, and
# `next` retries the same level from the banked score.
expect {
    m0 = stdio_update(init(1), "challenge")
    m1 = stdio_update(m0, "answer 1")
    m2 = stdio_update(m1, "answer 1")
    m3 = stdio_update(m2, "answer 1")
    m4 = stdio_update(m3, "next")
    m1.challenge_lives == 2 and m2.challenge_lives == 1 and Str.contains(m2.stdio_reply, "DANGER")
        and m3.challenge_phase == "lost" and m3.challenge_lives == 0 and Str.contains(m3.stdio_reply, "LOSE grade F")
        and m4.challenge_phase == "active" and m4.challenge_level == 1 and m4.challenge_round == 1
        and m4.challenge_score == 0 and m4.challenge_lives == 3
}

# Hint costs 20 once, lowers the grade to A, and `next` after a WIN banks
# the score into harder level 2.
expect {
    m0 = stdio_update(init(1), "Challenge")
    m1 = stdio_update(m0, "answer 4")
    m2 = stdio_update(m1, "Hint")
    m3 = stdio_update(m2, "hint")
    m4 = stdio_update(m3, "answer 4")
    m5 = stdio_update(m4, "answer 3")
    m6 = stdio_update(m5, "answer 1")
    m7 = stdio_update(m6, "answer 4")
    m8 = stdio_update(m7, "answer 4")
    m9 = stdio_update(m8, "Next")
    m1.challenge_score == 100 and m2.challenge_score == 80 and Str.contains(m2.stdio_reply, "HINT (-20)")
        and m3.challenge_score == 80 and m8.challenge_phase == "won" and m8.challenge_score == 730
        and Str.contains(m8.stdio_reply, "WIN grade A")
        and m9.challenge_phase == "active" and m9.challenge_level == 2 and m9.challenge_round == 1
        and m9.challenge_score == 730 and m9.challenge_banked == 730 and m9.challenge_lives == 3
}

# Tool and unknown commands are blocked with feedback during a challenge,
# invalid answers cost no life, and quit/reset preserves forum state while
# idle `quit` still exits the app.
expect {
    m0 = stdio_update(init(1), "topic general Hello")
    m1 = stdio_update(m0, "challenge")
    m2 = stdio_update(m1, "topic general Sneaky")
    m3 = stdio_update(m2, "frobnicate")
    m4 = stdio_update(m3, "answer 9")
    m5 = stdio_update(m4, "answer 1")
    m6 = stdio_update(m5, "reset")
    m7 = stdio_update(m6, "topic general Back")
    List.len(m0.topics) == 1 and List.len(m2.topics) == 1 and Str.contains(m2.stdio_reply, "Blocked")
        and Str.contains(m3.stdio_reply, "Blocked") and m4.challenge_lives == 3
        and Str.contains(m4.stdio_reply, "Invalid answer") and m5.challenge_lives == 2
        and m6.challenge_phase == "idle" and List.len(m6.topics) == 1 and List.len(m7.topics) == 2
        and stdio_update(m7, "quit").stdio_reply == "BYE"
}

# Button labels parse verbatim (brackets/case), challenge state round-trips
# through snapshot/restore, and idle snapshots stay legacy byte-identical.
expect {
    m0 = stdio_update(init(1), "[Challenge]")
    m1 = stdio_update(m0, "[4]")
    restored = restore(snapshot(m1))
    m0.challenge_phase == "active" and m1.challenge_round == 2 and m1.challenge_score == 100
        and Str.contains(snapshot(m1), "challenge_phase")
        and restored.challenge_phase == "active" and restored.challenge_round == 2 and restored.challenge_score == 100
        and snapshot(restored) == snapshot(m1)
        and !Str.contains(snapshot(init(1)), "challenge_phase")
        and snapshot(restore(snapshot(init(1)))) == snapshot(init(1))
}

# Idle controls give feedback instead of silence; the idle view only
# mentions the challenge, while the active view carries HUD + button row.
expect {
    idle_hint = stdio_update(init(1), "hint")
    idle_next = stdio_update(init(1), "next")
    help = stdio_update(init(1), "help")
    active = stdio_update(init(1), "challenge")
    Str.contains(idle_hint.stdio_reply, "No challenge") and Str.contains(idle_next.stdio_reply, "No challenge")
        and Str.contains(help.stdio_reply, "challenge") and Str.contains(view(init(1)), "Moderation Triage")
        and !Str.contains(view(init(1)), "Buttons:")
        and Str.contains(view(active), "CHALLENGE level=1")
        and Str.contains(view(active), "Buttons: [1] [2] [3] [4] [Hint] [Next] [Quit] [Help]")
}
