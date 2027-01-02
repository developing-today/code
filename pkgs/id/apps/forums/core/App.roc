import primitives.Primitives
import social_api.SocialApi
import transclude.Transclude
import lib.Line
import lib.RocJson
import lib.Ui
import lib.RocText
import kit.Commands
import primitives.OptionalCap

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
##   rounds, 3 lives, decaying points + streak bonus, capped hints paid from
##   score (banked score included, so reset cannot refund them) or as debt,
##   WIN/LOSE grade, `next` banking into a harder set (fresh question set,
##   pricier hints, faster decay), and `reset` replaying the current level
##   from the banked score. Hints used, hint debt and per-round wrong picks
##   survive reset/retry/quit/restart until a WIN is banked, so neither the
##   hint cap nor wrong-pick point decay can be farmed away. The seed
##   rotates the option order. A state-aware `Buttons:` row is always declared in the
##   view; every label works typed verbatim.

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
    local_only : Bool,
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
    challenge_debt : U64,
    challenge_seed : U64,
    challenge_wrongs : U64,
    refused_caps : List(Str),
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

offline_seed : U64
offline_seed = 18446744073709551615

init : U64 -> Model
init = |seed| {
    local_only: seed == offline_seed,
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
    stdio_reply: "READY Forums boards=1 theme=default Buttons: [Challenge] [Help]",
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
    challenge_debt: 0,
    challenge_seed: if seed == offline_seed { 0 } else { seed % 1000000 },
    challenge_wrongs: 0,
    refused_caps: [],
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

# --- WASM / World update ---------------------------------------------------

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, raw)
    if cap_res.handled {
        { ..m, refused_caps: cap_res.refused_caps }
    } else {
        { ..id_raw_update({ ..m, refused_caps: cap_res.refused_caps }, pid, raw), refused_caps: cap_res.refused_caps }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, pid, ev|
    if model.local_only and pid == 0 {
        model
    } else {
        Commands.route_event(model, pid, ev, { json: apply_json_cmd, line: apply_line_cmd })
    }

apply_json_cmd : Model, RocJson -> Model
apply_json_cmd = |model, doc| {
    kind = RocJson.get_string_or(doc, "kind", "")
    if kind == "challenge" {
        cmd = Line.parse_line(RocJson.get_string_or(doc, "command", "challenge"))
        challenge_cmd(model, normalize_verb(cmd.command), Line.arg(cmd, 0) ?? "", Line.arg(cmd, 1) ?? "")
    } else if model.challenge_phase != "idle" {
        with_feedback(model, "Blocked: forum changes are paused during Moderation Triage - quit to return to the tools.")
    } else if kind == "board" or kind == "CreateBoard" {
        id = RocJson.get_string_or(doc, "id", "")
        name = RocJson.get_string_or(doc, "name", "")
        parent = RocJson.get_string_or(doc, "parent", "")
        if id == "" {
            { ..model, outcome: "bad_args", stdio_reply: "ERR: board needs an id - nothing changed. Buttons: [Challenge] [Help]" }
        } else {
            b = { id: id, name: if name == "" { id } else { name }, parent: parent }
            { ..model, boards: List.append(model.boards, b), outcome: "board-created", stdio_reply: "BOARD_CREATED id=${id} Buttons: [Challenge] [Help]" }
        }
    } else if kind == "topic" or kind == "CreateTopic" {
        m1 = create_topic(
            model,
            RocJson.get_string_or(doc, "id", ""),
            RocJson.get_string_or(doc, "board", ""),
            RocJson.get_string_or(doc, "author", ""),
            RocJson.get_string_or(doc, "title", ""),
            RocJson.get_string_or(doc, "body", ""),
        )
        { ..m1, stdio_reply: "TOPIC_CREATED count=${U64.to_str(List.len(m1.topics))} Buttons: [Challenge] [Help]" }
    } else if kind == "post" or kind == "reply" or kind == "Reply" {
        m1 = add_post(
            model,
            RocJson.get_string_or(doc, "id", ""),
            RocJson.get_string_or(doc, "topic_id", ""),
            RocJson.get_string_or(doc, "parent_ref", ""),
            RocJson.get_string_or(doc, "author", ""),
            RocJson.get_string_or(doc, "body", ""),
        )
        { ..m1, stdio_reply: "POST outcome=${m1.outcome} count=${U64.to_str(List.len(m1.posts))} Buttons: [Challenge] [Help]" }
    } else if kind == "poll" or kind == "CreatePoll" {
        tid = RocJson.get_string_or(doc, "topic_id", "")
        q = RocJson.get_string_or(doc, "question", "")
        opts = List.map(RocJson.get_array_or(doc, "options", []), |v| { label: as_str_or_empty(v), votes: 0 })
        pid_str = "poll-${U64.to_str(List.len(model.polls) + 1)}"
        if q == "" or List.len(opts) < 2 {
            { ..model, outcome: "bad_args", stdio_reply: "ERR: poll needs a question and at least 2 options - nothing changed. Buttons: [Challenge] [Help]" }
        } else {
            { ..model, polls: List.append(model.polls, { id: pid_str, topic_id: tid, question: q, options: opts }), outcome: "poll-created", stdio_reply: "POLL_CREATED id=${pid_str} Buttons: [Challenge] [Help]" }
        }
    } else if kind == "vote" or kind == "Vote" {
        m1 = vote_poll(model, RocJson.get_string_or(doc, "poll_id", ""), RocJson.get_number_u64_or(doc, "option", 0))
        { ..m1, stdio_reply: "VOTE outcome=${m1.outcome} Buttons: [Challenge] [Help]" }
    } else if kind == "moderate" or kind == "Moderate" {
        m1 = moderate(model, RocJson.get_string_or(doc, "topic_id", ""), RocJson.get_string_or(doc, "post_id", ""), RocJson.get_string_or(doc, "action", ""), RocJson.get_string_or(doc, "moderator", ""), RocJson.get_string_or(doc, "role", ""))
        { ..m1, stdio_reply: "MODERATED outcome=${m1.outcome} Buttons: [Challenge] [Help]" }
    } else if kind == "theme" or kind == "SetTheme" {
        m1 = set_theme(model, RocJson.get_string_or(doc, "name", ""), RocJson.get_string_or(doc, "tokens", ""))
        { ..m1, stdio_reply: "THEME active=${m1.active_theme} outcome=${m1.outcome} Buttons: [Challenge] [Help]" }
    } else if kind == "app_result" {
        m1 = add_app_result(model, RocJson.get_string_or(doc, "id", ""), RocJson.get_string_or(doc, "app_id", ""), RocJson.get_string_or(doc, "result_kind", ""), RocJson.get_string_or(doc, "summary", ""), RocJson.get_bool_or(doc, "attested", Bool.False))
        { ..m1, stdio_reply: "APP_RESULT outcome=${m1.outcome} Buttons: [Challenge] [Help]" }
    } else {
        { ..model, outcome: "bad_args", stdio_reply: "ERR: unknown kind - nothing changed. Buttons: [Challenge] [Help]" }
    }
}

stdio_update : Model, Str -> Model
stdio_update = |model, raw_line| {
    # Canonicalise challenge aliases (case/brackets/number words) before the
    # command is recorded in last_payload/snapshots, so [3], 3 and ANSWER
    # three all record as `answer 3`. Forum free-text keeps its raw form.
    cmd = Line.parse_line(raw_line)
    canon = canonical_challenge_payload(normalize_verb(cmd.command), Line.arg(cmd, 0) ?? "")
    base = { ..model, events: model.events + 1, last_payload: if canon == "" { raw_line } else { canon } }
    apply_line_cmd(base, raw_line)
}

canonical_challenge_payload : Str, Str -> Str
canonical_challenge_payload = |verb, arg0|
    if verb == "answer" {
        n = parse_answer_number(arg0)
        if n >= 1 and n <= 4 { "answer ${U64.to_str(n)}" } else { "answer invalid" }
    } else if parse_answer_number(verb) > 0 {
        n = parse_answer_number(verb)
        if n >= 1 and n <= 4 { "answer ${U64.to_str(n)}" } else { "answer invalid" }
    } else if verb == "challenge" or verb == "play" {
        "challenge"
    } else if verb == "hint" or verb == "next" or verb == "quit" or verb == "reset" or verb == "help" or verb == "undo" {
        verb
    } else {
        ""
    }

stdio_view : Model -> Str
stdio_view = |model| Line.format_line(model.stdio_reply)

apply_line_cmd : Model, Str -> Model
apply_line_cmd = |model, raw_line| {
    cmd = Line.parse_line(raw_line)
    verb = normalize_verb(cmd.command)
    arg0 = Line.arg(cmd, 0) ?? ""
    arg1 = Line.arg(cmd, 1) ?? ""
    if verb == "" {
        challenge_cmd(model, verb, arg0, arg1)
    } else if model.challenge_phase != "idle" {
        challenge_cmd(model, verb, arg0, arg1)
    } else if verb == "challenge" or verb == "play" or verb == "answer" or verb == "hint" or verb == "next" or verb == "reset" or verb == "undo" or parse_answer_number(verb) > 0 {
        challenge_cmd(model, verb, arg0, arg1)
    } else {
        apply_tool_cmd(model, cmd, verb)
    }
}

apply_tool_cmd = |model, cmd, verb| {
    match verb {
        "" => { ..model, stdio_reply: "ERROR: empty command - nothing changed. Type help, or challenge to play Moderation Triage. Buttons: [Challenge] [Help]" }
        "quit" =>
            if (Line.arg(cmd, 0) ?? "") != "" {
                { ..model, stdio_reply: "ERROR: unexpected extra words after quit - nothing changed. Buttons: [Challenge] [Help]" }
            } else {
                { ..model, outcome: "quit", stdio_reply: "BYE" }
            }
        "board" => {
            id = Line.arg(cmd, 0) ?? ""
            parent = Line.arg(cmd, 1) ?? ""
            if (Line.arg(cmd, 2) ?? "") != "" {
                { ..model, stdio_reply: "ERR: unexpected extra words - usage board <id> [parent] Buttons: [Challenge] [Help]" }
            } else if id == "" {
                { ..model, stdio_reply: "ERR: usage board <id> [parent] Buttons: [Challenge] [Help]" }
            } else {
                b = { id: id, name: id, parent: parent }
                { ..model, boards: List.append(model.boards, b), outcome: "board-created", stdio_reply: "BOARD_CREATED id=${id} Buttons: [Challenge] [Help]" }
            }
        }
        "topic" => {
            rest = tail_after_first_space(cmd.raw)
            sp = RocText.split_first_word(rest)
            if sp.first == "" {
                { ..model, stdio_reply: "ERR: usage topic <board> <title> Buttons: [Challenge] [Help]" }
            } else {
                m1 = create_topic(model, "", sp.first, "guest", sp.rest, sp.rest)
                { ..m1, stdio_reply: "TOPIC_CREATED count=${U64.to_str(List.len(m1.topics))} Buttons: [Challenge] [Help]" }
            }
        }
        "reply" => {
            rest = tail_after_first_space(cmd.raw)
            sp = RocText.split_first_word(rest)
            if sp.first == "" or sp.rest == "" {
                { ..model, stdio_reply: "ERR: usage reply <topic_id> <body> Buttons: [Challenge] [Help]" }
            } else {
                m1 = add_post(model, "", sp.first, "", "guest", sp.rest)
                { ..m1, stdio_reply: "POST_CREATED count=${U64.to_str(List.len(m1.posts))} Buttons: [Challenge] [Help]" }
            }
        }
        "hide" => {
            tid = Line.arg(cmd, 0) ?? ""
            pid_str = Line.arg(cmd, 1) ?? ""
            if (Line.arg(cmd, 2) ?? "") != "" {
                { ..model, stdio_reply: "ERR: unexpected extra words - usage hide <topic_id> <post_id> Buttons: [Challenge] [Help]" }
            } else {
                m1 = moderate(model, tid, pid_str, "hide", "mod", "moderator")
                { ..m1, stdio_reply: "MODERATED action=hide outcome=${m1.outcome} Buttons: [Challenge] [Help]" }
            }
        }
        "theme" => {
            name = tail_after_first_space(cmd.raw)
            m1 = set_theme(model, name, name)
            { ..m1, stdio_reply: "THEME active=${m1.active_theme} outcome=${m1.outcome} Buttons: [Challenge] [Help]" }
        }
        "list" =>
            if (Line.arg(cmd, 0) ?? "") != "" {
                { ..model, stdio_reply: "ERROR: unexpected extra words after list - nothing changed. Buttons: [Challenge] [Help]" }
            } else {
                vis = List.keep_if(model.posts, |p| !p.hidden)
                {
                    ..model,
                    stdio_reply: "FORUM boards=${U64.to_str(List.len(model.boards))} topics=${U64.to_str(List.len(model.topics))} visible_posts=${U64.to_str(List.len(vis))} Buttons: [Challenge] [Help]",
                }
            }
        "help" =>
            if (Line.arg(cmd, 0) ?? "") != "" {
                { ..model, stdio_reply: "ERROR: unexpected extra words after help - nothing changed. Buttons: [Challenge] [Help]" }
            } else {
                {
                    ..model,
                    stdio_reply: "COMMANDS: board <id> [parent] | topic <board> <title> | reply <topic_id> <body> | hide <topic_id> <post_id> | theme <name> | list | quit | challenge (Moderation Triage: GOAL clear 6 rounds before 3 wrong picks; answer <1-4>, hint capped and costed as score/debt, hints/debt/wrong-pick decay carry over until a WIN is banked, next banks a WIN into a fresh harder question set or retries a LOSE, reset replays the level from the banked score, quit returns here; picks are final, no undo) Buttons: [Challenge] [Help]",
                }
            }
        _ => { ..model, stdio_reply: "ERR: unknown_command - type help for forum commands, or challenge to play Moderation Triage. Buttons: [Challenge] [Help]" }
    }
}

# --- Moderation Triage challenge -------------------------------------------
#
# Arcade mode over this app's own moderation rules (tombstone hide, pin,
# lock, data-only themes, non-renumbering post numbers): 6 escalating
# rounds, 3 lives, points decay with wrong tries plus a streak bonus, the
# seed rotates the option order, hints are capped per level and paid from
# score (banked score included, so reset cannot refund a hint) or as debt
# (repaid from future points, so hints are never free at score 0); hints
# used, debt and per-round wrong picks survive reset/retry/quit/restart
# until a WIN is banked. `next` banks a won
# set into a harder level or retries a lost one, `reset` replays the
# current level from the banked score, and `quit` returns to the forum
# tools untouched. Picks are final: there is no undo refunding lives,
# tries, hints or score. Button labels parse verbatim: case and
# surrounding brackets are ignored, so [Challenge], Challenge and
# challenge are the same command, canonicalised before recording.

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

# 1-4 for a valid pick, 9 for a numeric pick outside 1-4 (so `0`, `5`,
# `10` and `five` get loud invalid-answer feedback instead of falling
# through to unknown-command), 0 for non-numeric input.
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
    } else if t == "five" or t == "six" or t == "seven" or t == "eight" or t == "nine" or t == "zero" {
        9
    } else if List.len(bytes) == 1 and RocText.byte_at(bytes, 0) == 49 {
        1
    } else if List.len(bytes) == 1 and RocText.byte_at(bytes, 0) == 50 {
        2
    } else if List.len(bytes) == 1 and RocText.byte_at(bytes, 0) == 51 {
        3
    } else if List.len(bytes) == 1 and RocText.byte_at(bytes, 0) == 52 {
        4
    } else if !List.is_empty(bytes) and List.all(bytes, |b| b >= 48 and b <= 57) {
        9
    } else {
        0
    }
}

hint_cost : U64 -> U64
hint_cost = |level|
    if level <= 1 {
        20
    } else if level == 2 {
        30
    } else if level == 3 {
        40
    } else {
        50
    }

hint_cap : U64 -> U64
hint_cap = |level| if level >= 3 { 2 } else { 3 }

cap_u64 : U64, U64 -> U64
cap_u64 = |v, max| if v > max { max } else { v }

# Per-round wrong picks, packed 2 bits per round (rounds 1-6, each capped
# at 3). This survives reset/retry/quit/restart until a WIN is banked, so
# resetting after a wrong pick restores lives but never refunds that
# round's point decay or grade - elimination-oracle farming still pays.
pow4 : U64 -> U64
pow4 = |n|
    match n {
        0 => 1
        1 => 4
        2 => 16
        3 => 64
        4 => 256
        _ => 1024
    }

wrongs_for_round : U64, U64 -> U64
wrongs_for_round = |packed, round|
    if round < 1 or round > 6 { 0 } else { (packed // pow4(round - 1)) % 4 }

bump_wrongs : U64, U64 -> U64
bump_wrongs = |packed, round|
    if wrongs_for_round(packed, round) >= 3 { packed } else { packed + pow4(round - 1) }

total_wrongs : U64 -> U64
total_wrongs = |packed|
    wrongs_for_round(packed, 1) + wrongs_for_round(packed, 2) + wrongs_for_round(packed, 3)
        + wrongs_for_round(packed, 4) + wrongs_for_round(packed, 5) + wrongs_for_round(packed, 6)

challenge_cmd : Model, Str, Str, Str -> Model
challenge_cmd = |model, verb, arg0, arg1|
    if verb == "" {
        challenge_error(model, "ERROR: empty command - nothing changed, no life or points lost.")
    } else if verb == "answer" and arg0 == "" {
        challenge_error(model, "ERROR: Invalid answer - usage answer <1-4> (no life lost).")
    } else if verb == "answer" and arg1 != "" {
        challenge_error(model, "ERROR: unexpected extra words after answer - nothing changed, no life or points lost.")
    } else if arg0 != "" and (verb == "challenge" or verb == "play" or verb == "hint" or verb == "next" or verb == "quit" or verb == "reset" or verb == "help" or verb == "undo" or parse_answer_number(verb) > 0) {
        # Every other challenge verb takes no argument; extra words are
        # never silently swallowed (and never echoed into feedback).
        # Unknown/forum verbs fall through to the Blocked feedback below.
        challenge_error(model, "ERROR: unexpected extra words - nothing changed, no life or points lost.")
    } else if verb == "challenge" or verb == "play" {
        if model.challenge_phase == "active" {
            with_feedback(model, "Already triaging - finish this set, reset to replay this level from the banked score, or quit to return to the forums.")
        } else {
            debt_note = if model.challenge_debt > 0 { " Hint debt ${U64.to_str(model.challenge_debt)} carries over and is repaid from points you earn." } else { "" }
            fresh = model.challenge_phase == "won"
            carry_hints = if fresh { 0 } else { model.challenge_hints }
            carry_wrongs = if fresh { 0 } else { model.challenge_wrongs }
            carry_note = if carry_hints > 0 or carry_wrongs > 0 { " Hints used (${U64.to_str(carry_hints)}) and wrong-pick decay carry over until a WIN is banked." } else { "" }
            start_challenge(model, 1, 0, 0, carry_hints, carry_wrongs, "Moderation Triage: GOAL clear all 6 rounds before 3 wrong picks end the set. Wrong picks cost a life and decay the points; correct picks add a streak bonus. Hints are capped per level and paid from score or debt.${debt_note}${carry_note}")
        }
    } else if verb == "reset" {
        if model.challenge_phase == "idle" {
            { ..model, stdio_reply: "No challenge running - nothing to reset; type challenge to play Moderation Triage. Buttons: [Challenge] [Help]" }
        } else {
            start_challenge(model, model.challenge_level, model.challenge_banked, model.challenge_banked, model.challenge_hints, model.challenge_wrongs, "Reset: replaying level ${U64.to_str(model.challenge_level)} from the banked score ${U64.to_str(model.challenge_banked)} - forum state, seed, hints used (${U64.to_str(model.challenge_hints)}/${U64.to_str(hint_cap(model.challenge_level))}), hint debt ${U64.to_str(model.challenge_debt)} and wrong-pick decay preserved.")
        }
    } else if verb == "quit" {
        if model.challenge_phase == "idle" {
            { ..model, stdio_reply: "No challenge running - type challenge to play Moderation Triage. Buttons: [Challenge] [Help]" }
        } else {
            quit_challenge(model)
        }
    } else if verb == "undo" {
        challenge_error(model, "ERROR: picks are final - no undo, so lives, tries, hints and score are never refunded. Reset replays the level from the banked score (hints used, hint debt and wrong-pick decay carry over).")
    } else if verb == "help" {
        if model.challenge_phase == "idle" {
            { ..model, stdio_reply: "No challenge running - type challenge to play Moderation Triage. Buttons: [Challenge] [Help]" }
        } else {
            with_feedback(model, "Controls: answer 1-4 (or tap the number buttons), hint costs ${U64.to_str(hint_cost(model.challenge_level))} from score or debt (cap ${U64.to_str(hint_cap(model.challenge_level))} per level; hints used, debt and wrong-pick decay survive reset/retry/quit/restart until a WIN is banked), next banks a WIN into a harder level or retries a LOSE, reset replays this level from the banked score, quit returns to the forums with tool state preserved. Picks are final - no undo.")
        }
    } else if verb == "hint" {
        hint_challenge(model)
    } else if verb == "next" {
        next_challenge(model)
    } else if verb == "answer" or parse_answer_number(verb) > 0 {
        n = if verb == "answer" { parse_answer_number(arg0) } else { parse_answer_number(verb) }
        answer_challenge(model, n)
    } else if model.challenge_phase == "idle" {
        { ..model, stdio_reply: "ERR: unknown_command - type help for forum commands, or challenge to play Moderation Triage. Buttons: [Challenge] [Help]" }
    } else {
        with_feedback(model, "Blocked: that command is paused during Moderation Triage - use answer 1-4, hint, reset, help, or quit to return to the forum tools.")
    }

challenge_error : Model, Str -> Model
challenge_error = |model, msg|
    if model.challenge_phase == "idle" {
        { ..model, stdio_reply: "${msg} Buttons: [Challenge] [Help]" }
    } else {
        with_feedback(model, msg)
    }

with_feedback : Model, Str -> Model
with_feedback = |model, msg| {
    m = { ..model, challenge_feedback: msg }
    { ..m, stdio_reply: challenge_reply(m) }
}

start_challenge : Model, U64, U64, U64, U64, U64, Str -> Model
start_challenge = |model, level, score, banked, hints, wrongs, feedback| {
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
        challenge_hints: hints,
        challenge_hint_used: Bool.False,
        challenge_wrongs: wrongs,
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
    debt_note = if model.challenge_debt > 0 { " Hint debt ${U64.to_str(model.challenge_debt)} carries over to your next set." } else { "" }
    fresh = model.challenge_phase == "won"
    carry_note = if !fresh and (model.challenge_hints > 0 or model.challenge_wrongs > 0) { " Hints used (${U64.to_str(model.challenge_hints)}) and wrong-pick decay carry over until a WIN is banked." } else { "" }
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
        challenge_hints: if fresh { 0 } else { model.challenge_hints },
        challenge_hint_used: Bool.False,
        challenge_wrongs: if fresh { 0 } else { model.challenge_wrongs },
        challenge_feedback: "",
        outcome: "challenge-quit",
        stdio_reply: "CHALLENGE QUIT level=${U64.to_str(level)} score=${U64.to_str(score)} set aside - forum tool state preserved (boards=${U64.to_str(boards)} topics=${U64.to_str(topics)}).${debt_note}${carry_note} Buttons: [Challenge] [Help]",
    }
}

hint_challenge : Model -> Model
hint_challenge = |model|
    if model.challenge_phase == "idle" {
        { ..model, stdio_reply: "No challenge running - type challenge to play Moderation Triage. Buttons: [Challenge] [Help]" }
    } else if model.challenge_phase != "active" {
        with_feedback(model, "Set finished - next for a harder set or a retry, reset to replay this level, challenge to restart, or quit for the forums.")
    } else if model.challenge_hint_used {
        with_feedback(model, "Hint already bought this round - no extra charge.")
    } else if model.challenge_hints >= hint_cap(model.challenge_level) {
        with_feedback(model, "ERROR: hint cap reached (${U64.to_str(hint_cap(model.challenge_level))} per level) - no charge, pick from the options.")
    } else {
        q = challenge_question(model.challenge_round, model.challenge_level)
        cost = hint_cost(model.challenge_level)
        paid = if model.challenge_score >= cost { cost } else { model.challenge_score }
        owed = cost - paid
        m = {
            ..model,
            challenge_score: model.challenge_score - paid,
            challenge_banked: if model.challenge_banked >= paid { model.challenge_banked - paid } else { 0 },
            challenge_debt: model.challenge_debt + owed,
            challenge_hints: model.challenge_hints + 1,
            challenge_hint_used: Bool.True,
            challenge_feedback: if owed == 0 {
                "HINT (-${U64.to_str(cost)}): ${q.hint}"
            } else {
                "HINT (-${U64.to_str(paid)} score, +${U64.to_str(owed)} debt): ${q.hint}"
            },
            outcome: "challenge-hint",
        }
        { ..m, stdio_reply: challenge_reply(m) }
    }

next_challenge : Model -> Model
next_challenge = |model|
    if model.challenge_phase == "idle" {
        { ..model, stdio_reply: "No challenge running - type challenge to play Moderation Triage. Buttons: [Challenge] [Help]" }
    } else if model.challenge_phase == "active" {
        with_feedback(model, "Finish this set first - next banks a WIN into a harder level, or retries a LOSE from the banked score.")
    } else if model.challenge_phase == "won" {
        next_level = cap_u64(model.challenge_level + 1, 20)
        start_challenge(model, next_level, model.challenge_score, model.challenge_score, 0, 0, "Banked ${U64.to_str(model.challenge_score)} - harder level ${U64.to_str(next_level)}: a fresh question set rotated by seed and level, hints cost ${U64.to_str(hint_cost(next_level))} (cap ${U64.to_str(hint_cap(next_level))}), points decay faster after a wrong pick, level bonus capped.")
    } else {
        start_challenge(model, model.challenge_level, model.challenge_banked, model.challenge_banked, model.challenge_hints, model.challenge_wrongs, "Retrying level ${U64.to_str(model.challenge_level)} from the banked score ${U64.to_str(model.challenge_banked)} - 3 fresh lives; hints used (${U64.to_str(model.challenge_hints)}/${U64.to_str(hint_cap(model.challenge_level))}), hint debt ${U64.to_str(model.challenge_debt)} and wrong-pick decay carry over.")
    }

answer_challenge : Model, U64 -> Model
answer_challenge = |model, n|
    if model.challenge_phase == "idle" {
        { ..model, stdio_reply: "No challenge running - type challenge to play Moderation Triage. Buttons: [Challenge] [Help]" }
    } else if model.challenge_phase != "active" {
        with_feedback(model, "Set finished - next for a harder set or a retry, reset to replay this level, challenge to restart, or quit for the forums.")
    } else if n < 1 or n > 4 {
        with_feedback(model, "ERROR: Invalid answer - pick 1, 2, 3 or 4 (no life lost).")
    } else {
        q = challenge_question(model.challenge_round, model.challenge_level)
        if n == correct_display_number(model, q) {
            carried = wrongs_for_round(model.challenge_wrongs, model.challenge_round)
            effective_tries = if carried > model.challenge_tries { carried } else { model.challenge_tries }
            base = if effective_tries == 0 {
                100
            } else if effective_tries == 1 {
                if model.challenge_level >= 5 { 40 } else if model.challenge_level >= 2 { 50 } else { 60 }
            } else if model.challenge_level >= 5 {
                10
            } else if model.challenge_level >= 2 {
                20
            } else {
                30
            }
            level_bonus = if model.challenge_level <= 1 {
                0
            } else if model.challenge_level >= 4 {
                75
            } else {
                (model.challenge_level - 1) * 25
            }
            points = base + cap_u64(model.challenge_streak, 6) * 10 + level_bonus
            debt_paid = if model.challenge_debt < points { model.challenge_debt } else { points }
            net = points - debt_paid
            new_score = cap_u64(model.challenge_score + net, 1000000)
            new_debt = model.challenge_debt - debt_paid
            new_streak = cap_u64(model.challenge_streak + 1, 6)
            points_note = if debt_paid > 0 {
                "+${U64.to_str(net)} (earned ${U64.to_str(points)}, -${U64.to_str(debt_paid)} hint debt)"
            } else {
                "+${U64.to_str(points)}"
            }
            if model.challenge_round >= 6 {
                grade = grade_str({ ..model, challenge_debt: new_debt })
                next_level = cap_u64(model.challenge_level + 1, 20)
                m = {
                    ..model,
                    challenge_phase: "won",
                    challenge_score: new_score,
                    challenge_debt: new_debt,
                    challenge_streak: new_streak,
                    challenge_tries: 0,
                    challenge_hint_used: Bool.False,
                    challenge_feedback: "CORRECT ${points_note}! ${q.explain} WIN grade ${grade} - final score ${U64.to_str(new_score)}. Next banks into harder level ${U64.to_str(next_level)}; reset replays this level from banked ${U64.to_str(model.challenge_banked)}; challenge restarts; quit returns to the forums.",
                    outcome: "challenge-won",
                }
                { ..m, stdio_reply: challenge_reply(m) }
            } else {
                m = {
                    ..model,
                    challenge_round: model.challenge_round + 1,
                    challenge_score: new_score,
                    challenge_debt: new_debt,
                    challenge_streak: new_streak,
                    challenge_tries: 0,
                    challenge_hint_used: Bool.False,
                    challenge_feedback: "CORRECT ${points_note}! ${q.explain}",
                    outcome: "challenge-correct",
                }
                { ..m, stdio_reply: challenge_reply(m) }
            }
        } else {
            lives_left = if model.challenge_lives > 0 { model.challenge_lives - 1 } else { 0 }
            new_wrongs = bump_wrongs(model.challenge_wrongs, model.challenge_round)
            correct_n = correct_display_number(model, q)
            correct_text = displayed_option(q, challenge_shift(model), correct_n - 1)
            if lives_left == 0 {
                m = {
                    ..model,
                    challenge_phase: "lost",
                    challenge_lives: 0,
                    challenge_streak: 0,
                    challenge_tries: model.challenge_tries + 1,
                    challenge_wrongs: new_wrongs,
                    challenge_feedback: "WRONG - correct was ${U64.to_str(correct_n)}) ${correct_text}. ${q.explain} LOSE grade F - score ${U64.to_str(model.challenge_score)}. Next or reset retries this level from banked ${U64.to_str(model.challenge_banked)} (hints used, hint debt ${U64.to_str(model.challenge_debt)} and wrong-pick decay carry over); challenge restarts; quit returns to the forums.",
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
                    challenge_wrongs: new_wrongs,
                    challenge_feedback: "WRONG - ${danger}lives left ${U64.to_str(lives_left)}, points for this round decay (decay sticks across reset/retry/quit). Hint costs ${U64.to_str(hint_cost(model.challenge_level))} (cap ${U64.to_str(hint_cap(model.challenge_level))} per level).",
                    outcome: "challenge-wrong",
                }
                { ..m, stdio_reply: challenge_reply(m) }
            }
        }
    }

grade_str : Model -> Str
grade_str = |model|
    if model.challenge_lives >= 3 and model.challenge_hints == 0 and model.challenge_debt == 0 and total_wrongs(model.challenge_wrongs) == 0 {
        "S"
    } else if model.challenge_lives >= 3 and total_wrongs(model.challenge_wrongs) == 0 {
        "A"
    } else if model.challenge_lives >= 2 {
        "B"
    } else if model.challenge_lives == 1 and model.challenge_hints <= 1 {
        "C"
    } else {
        "D"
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
    danger = if model.challenge_phase == "active" and model.challenge_lives == 1 {
        " DANGER: 1 life left - the next wrong pick loses the set!"
    } else {
        ""
    }
    grade_display = if model.challenge_phase == "lost" { "F" } else { grade_str(model) }
    "CHALLENGE level=${U64.to_str(model.challenge_level)} round=${U64.to_str(model.challenge_round)}/6 score=${U64.to_str(model.challenge_score)} banked=${U64.to_str(model.challenge_banked)} lives=${U64.to_str(model.challenge_lives)} streak=${U64.to_str(model.challenge_streak)} hints=${U64.to_str(model.challenge_hints)}/${U64.to_str(hint_cap(model.challenge_level))} debt=${U64.to_str(model.challenge_debt)} wrongs=${U64.to_str(total_wrongs(model.challenge_wrongs))} best_grade=${grade_display}${danger}"
}

goal_line : Model -> Str
goal_line = |model|
    if model.challenge_phase == "won" {
        "GOAL complete: all 6 rounds cleared at level ${U64.to_str(model.challenge_level)} - next banks the score into a harder level."
    } else if model.challenge_phase == "lost" {
        "GOAL failed: out of lives at level ${U64.to_str(model.challenge_level)} - next or reset retries this level from the banked score."
    } else if model.challenge_phase == "active" {
        "GOAL: clear all 6 rounds at level ${U64.to_str(model.challenge_level)} before 3 wrong picks end the set; points decay with wrong tries, hints cost ${U64.to_str(hint_cost(model.challenge_level))} (cap ${U64.to_str(hint_cap(model.challenge_level))} per level, unpaid cost becomes debt)."
    } else {
        "GOAL: Moderation Triage - clear 6 forum-moderation rounds before 3 wrong picks end the set."
    }

# State-aware declared button row: every label works typed verbatim in the
# state that shows it. No dead [Next] mid-set, and [Hint] disappears once
# this round's hint is bought or the per-level cap is reached.
buttons_row : Model -> Str
buttons_row = |model|
    if model.challenge_phase == "active" {
        hint_btn = if !model.challenge_hint_used and model.challenge_hints < hint_cap(model.challenge_level) {
            " [Hint]"
        } else {
            ""
        }
        "Buttons: [1] [2] [3] [4]${hint_btn} [Reset] [Quit] [Help]"
    } else if model.challenge_phase == "won" or model.challenge_phase == "lost" {
        "Buttons: [Next] [Challenge] [Reset] [Quit] [Help]"
    } else {
        "Buttons: [Challenge] [Help]"
    }

challenge_prompt : Model -> Str
challenge_prompt = |model|
    if model.challenge_phase == "active" {
        q = challenge_question(model.challenge_round, model.challenge_level)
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
        "${goal_line(model)} Round ${U64.to_str(model.challenge_round)}/6 ${q.title}: ${q.scenario}${twist} Options: 1) ${o1} 2) ${o2} 3) ${o3} 4) ${o4} ${buttons_row(model)}"
    } else if model.challenge_phase == "won" {
        "${goal_line(model)} WIN grade ${grade_str(model)} score=${U64.to_str(model.challenge_score)} ${buttons_row(model)}"
    } else if model.challenge_phase == "lost" {
        "${goal_line(model)} LOSE grade F score=${U64.to_str(model.challenge_score)} ${buttons_row(model)}"
    } else {
        "${goal_line(model)} ${buttons_row(model)}"
    }

# The seed rotates the option order (seed 0 keeps the legacy rotation, so
# legacy mid-set snapshots resume with the same layout). % keeps forged
# huge levels/seeds from recursing.
challenge_shift : Model -> U64
challenge_shift = |model| (model.challenge_level + model.challenge_round + model.challenge_seed) % 4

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

# Level 1 keeps the original set (legacy snapshots/layouts unchanged).
# Higher levels rotate through two harder variant sets, so memorised
# level-1 answers stop working: even levels use set B, odd levels >= 3
# use set C, on top of pricier hints and faster decay.
challenge_question : U64, U64 -> ChallengeQuestion
challenge_question = |round, level|
    if level == 2 or (level >= 4 and level % 2 == 0) {
        question_set_b(round)
    } else if level >= 3 {
        question_set_c(round)
    } else {
        question_set_a(round)
    }

question_set_b : U64 -> ChallengeQuestion
question_set_b = |round|
    match round {
        1 => {
            title: "Compromised regular",
            scenario: "A trusted regular's account suddenly drops the same crypto link into many topics. What is the moderator move?",
            options: ["Lock the whole board", "Pin the spam as a warning", "Hide the spam posts (tombstone, audit-logged)", "Delete every topic they touched"],
            correct: 2,
            hint: "Tombstone the spam; do not punish the board or renumber survivors.",
            explain: "Hidden spam keeps its post numbers and the audit log records each hide.",
        }
        2 => {
            title: "Corrected answer",
            scenario: "The pinned solve is now outdated and a corrected topic has been posted. Make the correction easy to find.",
            options: ["Pin the corrected topic", "Lock the corrected topic", "Hide the corrected topic", "Delete the board"],
            correct: 0,
            hint: "Pinning floats a topic; locking would stop follow-ups.",
            explain: "The corrected topic belongs pinned and open.",
        }
        3 => {
            title: "Warnings ignored",
            scenario: "A thread keeps reigniting into insults after two moderator warnings in the thread.",
            options: ["Pin the topic", "Start a poll about it", "Hide every post in the forum", "Lock the topic"],
            correct: 3,
            hint: "Locked topics reject new posts.",
            explain: "Locking freezes the one thread instead of erasing the forum.",
        }
        4 => {
            title: "Embarrassing bug report",
            scenario: "A member politely reports a bug that embarrasses the mod team and breaks no rule. The team wants it gone.",
            options: ["Hide the report", "Leave it visible", "Lock the topic", "Pin it as a warning"],
            correct: 1,
            hint: "Moderation is for rule breaks, not embarrassment.",
            explain: "No rule break means no tombstone.",
        }
        5 => {
            title: "Theme with handlers",
            scenario: "A submitted theme token carries an onerror handler and a javascript: link.",
            options: ["Refuse the executable theme", "Apply the theme", "Pin the theme", "Hide the newest post"],
            correct: 0,
            hint: "Themes here are data-only.",
            explain: "Theme validation rejects executable payloads however they are dressed up.",
        }
        _ => {
            title: "Sequence arithmetic",
            scenario: "Posts #4, #5 and #6 exist and #5 is hidden. What number does the next new post get?",
            options: ["#5", "#6", "#4", "#7"],
            correct: 3,
            hint: "The post sequence never reuses a tombstoned number.",
            explain: "The next post is #7; #5 stays a tombstone gap.",
        }
    }

question_set_c : U64 -> ChallengeQuestion
question_set_c = |round|
    match round {
        1 => {
            title: "Spam in a poll topic",
            scenario: "New accounts flood a legitimate poll topic with link replies. The poll itself is fine.",
            options: ["Hide the spam replies, keep the poll", "Lock the whole board", "Pin the spam", "Apply it as a theme"],
            correct: 0,
            hint: "Tombstone the replies; the poll is not the problem.",
            explain: "Hiding spam replies leaves the poll and post numbers intact.",
        }
        2 => {
            title: "Buried answer, live discussion",
            scenario: "The topic that solves the weekly question is buried, and members still need to ask follow-ups in it.",
            options: ["Lock the topic", "Hide the topic", "Delete the board", "Pin it and keep replies open"],
            correct: 3,
            hint: "Pinning floats a topic without closing it.",
            explain: "A pinned topic stays on top and stays open.",
        }
        3 => {
            title: "One hot thread",
            scenario: "One thread has derailed into insults while the rest of the board is calm.",
            options: ["Lock the whole board", "Lock that topic", "Pin the insults", "Hide every post in the forum"],
            correct: 1,
            hint: "Freeze the thread, not the board.",
            explain: "Locking the topic stops the escalation in place.",
        }
        4 => {
            title: "Criticism plus doxxing",
            scenario: "A post criticises a moderator and also publishes that moderator's home address.",
            options: ["Leave it all visible", "Pin it as a warning", "Hide the post (rule break, audit-logged)", "Lock the whole board"],
            correct: 2,
            hint: "Criticism is allowed; publishing private addresses is a rule break.",
            explain: "The doxxing makes it a tombstone case, recorded in the audit log.",
        }
        5 => {
            title: "Plain data theme",
            scenario: "A submitted theme contains only colour and font tokens - no script, handlers or links.",
            options: ["Refuse all themes", "Hide the newest post", "Lock the topic", "Apply the data-only theme"],
            correct: 3,
            hint: "Data-only themes are exactly what validation allows.",
            explain: "Colour/font tokens pass; executable payloads do not.",
        }
        _ => {
            title: "Two tombstones",
            scenario: "Posts #1, #2, #3 and #4 exist. Posts #2 and #3 are hidden. Which numbers stay visible?",
            options: ["#1 and #4", "#1 and #2", "#3 and #4", "#1 only"],
            correct: 0,
            hint: "Hiding never renumbers the survivors.",
            explain: "Visible posts keep #1 and #4; the gap is the tombstones.",
        }
    }

question_set_a : U64 -> ChallengeQuestion
question_set_a = |round|
    match round {
        1 => {
            title: "Spam flood",
            scenario: "A new account drops the same crypto link in 12 replies. What is the moderator move?",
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
    if !List.any(model.polls, |p| p.id == poll_id) {
        { ..model, outcome: "not-found", stdio_reply: "ERR: no such poll - nothing changed. Buttons: [Challenge] [Help]" }
    } else if !List.any(model.polls, |p| p.id == poll_id and opt_idx < List.len(p.options)) {
        { ..model, outcome: "bad_args", stdio_reply: "ERR: no such poll option - nothing changed. Buttons: [Challenge] [Help]" }
    } else {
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
}

moderate : Model, Str, Str, Str, Str, Str -> Model
moderate = |model, topic_id, post_id, action, moderator, role| {
    if role != "moderator" and role != "admin" {
        { ..model, outcome: "cap_denied" }
    } else if action != "hide" and action != "pin" and action != "lock" {
        { ..model, outcome: "bad_args" }
    } else if action == "hide" and !List.any(model.posts, |post| post.id == post_id) {
        { ..model, outcome: "not-found" }
    } else if action != "hide" and !List.any(model.topics, |t| t.id == topic_id) {
        { ..model, outcome: "not-found" }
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
    lname = lower_str(name)
    ltokens = lower_str(tokens)
    unsafe = Str.contains(lname, "<")
        or Str.contains(ltokens, "<")
        or Str.contains(ltokens, "javascript:")
        or Str.contains(lname, "javascript:")
        or Str.contains(ltokens, "onerror")
        or Str.contains(ltokens, "data:text/html")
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
    board_links = List.map(model.boards, |b| Ui.link("/forums/board/${b.id}", b.name))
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
        debt_note = if model.challenge_debt > 0 {
            " Hint debt ${U64.to_str(model.challenge_debt)} carries over to your next set."
        } else {
            ""
        }
        carry_note = if model.challenge_hints > 0 or model.challenge_wrongs > 0 {
            " Hints used (${U64.to_str(model.challenge_hints)}) and wrong-pick decay carry over until a WIN is banked."
        } else {
            ""
        }
        [Ui.section("Moderation Triage", [Ui.list("unordered", [
            Ui.item_text("${goal_line(model)}${debt_note}${carry_note}"),
            Ui.item_text(buttons_row(model)),
        ])])]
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
                Ui.section("Topics", [Ui.table_with_caps("Topics", Ui.default_table_caps, List.concat([header], topic_rows))]),
                Ui.section("Recent Replies", [Ui.list("unordered", post_items)]),
            ], List.concat(challenge_sections, [
                Ui.form("create_topic", [
                    Ui.field("text", "Title", "title", ""),
                    Ui.field("text", "Body", "body", ""),
                    Ui.button("post_topic", "Post Topic"),
                ]),
                Ui.status_bar_text(
                    "Forums",
                    "theme=${model.active_theme} boards=${U64.to_str(List.len(model.boards))} topics=${U64.to_str(List.len(model.topics))} audit=${U64.to_str(List.len(model.audit_log))} outcome=${model.outcome} challenge: type 'challenge' to play Moderation Triage",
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
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |model|
    if model.local_only {
        "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
    } else {
        "{\"v\":1,\"subscribe\":[\"boards\"],\"requests\":[]}"
    }

records : Model -> Str
records = |model| {
    vis_posts = List.keep_if(model.posts, |p| !p.hidden)
    b_j = Str.join_with(List.map(model.boards, encode_board), ",")
    t_j = Str.join_with(List.map(model.topics, encode_topic), ",")
    p_j = Str.join_with(List.map(vis_posts, encode_post), ",")
    a_j = Str.join_with(List.map(model.audit_log, encode_audit), ",")
    ar_j = Str.join_with(List.map(model.app_results, encode_app_result), ",")
    poll_j = Str.join_with(List.map(model.polls, encode_poll), ",")
    trefs_j = Str.join_with(List.map(forums_transclude_refs(model), Line.json_quote), ",")
    "{\"app_id\":\"forums\",\"events\":${U64.to_str(model.events)},\"last_participant\":${U64.to_str(model.last_participant)},\"last_payload\":${Line.json_quote(model.last_payload)},\"active_theme\":${Line.json_quote(model.active_theme)},\"outcome\":${Line.json_quote(model.outcome)},\"boards\":[${b_j}],\"topics\":[${t_j}],\"posts\":[${p_j}],\"audit_log\":[${a_j}],\"app_results\":[${ar_j}],\"polls\":[${poll_j}],\"transclude_refs\":[${trefs_j}]}"
}

encode_board : Board -> Str
encode_board = |b| "{\"id\":${Line.json_quote(b.id)},\"name\":${Line.json_quote(b.name)},\"parent\":${Line.json_quote(b.parent)}}"

encode_topic : Topic -> Str
encode_topic = |t| "{\"id\":${Line.json_quote(t.id)},\"uri\":${Line.json_quote(thread_uri(t.id))},\"board\":${Line.json_quote(t.board)},\"author\":${Line.json_quote(t.author)},\"title\":${Line.json_quote(t.title)},\"body\":${Line.json_quote(t.body)},\"pinned\":${bool_str(t.pinned)},\"locked\":${bool_str(t.locked)},\"post_seq\":${U64.to_str(t.post_seq)}}"

encode_post : Post -> Str
encode_post = |p| "{\"id\":${Line.json_quote(p.id)},\"topic_id\":${Line.json_quote(p.topic_id)},\"post_number\":${U64.to_str(p.post_number)},\"parent_ref\":${Line.json_quote(p.parent_ref)},\"display_depth\":${U64.to_str(p.depth)},\"author\":${Line.json_quote(p.author)},\"body\":${Line.json_quote(p.body)},\"hidden\":${bool_str(p.hidden)}}"

encode_poll_option : PollOption -> Str
encode_poll_option = |o| "{\"label\":${Line.json_quote(o.label)},\"votes\":${U64.to_str(o.votes)}}"

encode_poll : Poll -> Str
encode_poll = |poll| {
    opts = Str.join_with(List.map(poll.options, encode_poll_option), ",")
    "{\"id\":${Line.json_quote(poll.id)},\"topic_id\":${Line.json_quote(poll.topic_id)},\"question\":${Line.json_quote(poll.question)},\"options\":[${opts}]}"
}

encode_audit : ModAudit -> Str
encode_audit = |a| "{\"seq\":${U64.to_str(a.seq)},\"topic_id\":${Line.json_quote(a.topic_id)},\"post_id\":${Line.json_quote(a.post_id)},\"action\":${Line.json_quote(a.action)},\"moderator\":${Line.json_quote(a.moderator)}}"

encode_app_result : AppResultItem -> Str
encode_app_result = |r| "{\"id\":${Line.json_quote(r.id)},\"app_id\":${Line.json_quote(r.app_id)},\"result_kind\":${Line.json_quote(r.result_kind)},\"summary\":${Line.json_quote(r.summary)},\"badge\":${Line.json_quote(r.badge)}}"

snapshot : Model -> Str
snapshot = |model| {
    mode_field = if model.local_only { ",\"local_only\":true" } else { "" }
    b_j = Str.join_with(List.map(model.boards, encode_board), ",")
    t_j = Str.join_with(List.map(model.topics, encode_topic), ",")
    p_j = Str.join_with(List.map(model.posts, encode_post), ",")
    a_j = Str.join_with(List.map(model.audit_log, encode_audit), ",")
    ar_j = Str.join_with(List.map(model.app_results, encode_app_result), ",")
    # Additive only: no polls, and idle with no debt/seed/carried
    # hints/wrongs, adds nothing, so legacy snapshots stay byte-identical.
    # Idle carried state (which survives quit) is stored as extra fields; a
    # running/finished set stores the full challenge_* block, with
    # challenge_wrongs appended only when nonzero.
    poll_j = if List.is_empty(model.polls) {
        ""
    } else {
        ",\"polls\":[${Str.join_with(List.map(model.polls, encode_poll), ",")}]"
    }
    wrongs_j = if model.challenge_wrongs == 0 { "" } else { ",\"challenge_wrongs\":${U64.to_str(model.challenge_wrongs)}" }
    c_j = if model.challenge_phase == "idle" and model.challenge_debt == 0 and model.challenge_seed == 0 and model.challenge_hints == 0 and model.challenge_wrongs == 0 {
        ""
    } else if model.challenge_phase == "idle" {
        ",\"challenge_debt\":${U64.to_str(model.challenge_debt)},\"challenge_seed\":${U64.to_str(model.challenge_seed)},\"challenge_hints\":${U64.to_str(model.challenge_hints)},\"challenge_wrongs\":${U64.to_str(model.challenge_wrongs)}"
    } else {
        ",\"challenge_phase\":${Line.json_quote(model.challenge_phase)},\"challenge_level\":${U64.to_str(model.challenge_level)},\"challenge_round\":${U64.to_str(model.challenge_round)},\"challenge_score\":${U64.to_str(model.challenge_score)},\"challenge_banked\":${U64.to_str(model.challenge_banked)},\"challenge_lives\":${U64.to_str(model.challenge_lives)},\"challenge_tries\":${U64.to_str(model.challenge_tries)},\"challenge_streak\":${U64.to_str(model.challenge_streak)},\"challenge_hints\":${U64.to_str(model.challenge_hints)},\"challenge_hint_used\":${bool_str(model.challenge_hint_used)},\"challenge_feedback\":${Line.json_quote(model.challenge_feedback)},\"challenge_debt\":${U64.to_str(model.challenge_debt)},\"challenge_seed\":${U64.to_str(model.challenge_seed)}${wrongs_j}"
    }
    "{\"v\":\"BB1\"${mode_field},\"events\":${U64.to_str(model.events)},\"lp\":${U64.to_str(model.last_participant)},\"pl\":${Line.json_quote(model.last_payload)},\"theme\":${Line.json_quote(model.active_theme)},\"outcome\":${Line.json_quote(model.outcome)},\"boards\":[${b_j}],\"topics\":[${t_j}],\"posts\":[${p_j}],\"audit_log\":[${a_j}],\"app_results\":[${ar_j}]${poll_j}${c_j}}"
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
                post_seq: cap_u64(RocJson.get_number_u64_or(i, "post_seq", 0), 1000000),
            })
            posts = List.map(RocJson.get_array_or(doc, "posts", []), |i| {
                id: RocJson.get_string_or(i, "id", ""),
                topic_id: RocJson.get_string_or(i, "topic_id", ""),
                post_number: cap_u64(RocJson.get_number_u64_or(i, "post_number", 0), 1000000),
                parent_ref: RocJson.get_string_or(i, "parent_ref", ""),
                depth: cap_u64(RocJson.get_number_u64_or(i, "display_depth", 0), 32),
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
            polls = List.map(RocJson.get_array_or(doc, "polls", []), |i| {
                id: RocJson.get_string_or(i, "id", ""),
                topic_id: RocJson.get_string_or(i, "topic_id", ""),
                question: RocJson.get_string_or(i, "question", ""),
                options: List.map(RocJson.get_array_or(i, "options", []), |o| { label: RocJson.get_string_or(o, "label", ""), votes: cap_u64(RocJson.get_number_u64_or(o, "votes", 0), 1000000) }),
            })
            theme_raw = RocJson.get_string_or(doc, "theme", "")
            theme_safe = if theme_raw == "" or Str.contains(theme_raw, "<") or Str.contains(lower_str(theme_raw), "javascript:") { "default" } else { theme_raw }
            # Forged snapshots are bounded: every challenge number is
            # capped to its legit range, an active set with 0 lives is a
            # loss, and feedback carrying a fake button row (or absurdly
            # long) is replaced. Legacy snapshots without debt/seed fields
            # restore as debt 0 / seed 0 (the legacy option rotation).
            c_phase_raw = RocJson.get_string_or(doc, "challenge_phase", "idle")
            c_phase0 = if c_phase_raw == "active" or c_phase_raw == "won" or c_phase_raw == "lost" { c_phase_raw } else { "idle" }
            c_level_raw = RocJson.get_number_u64_or(doc, "challenge_level", 0)
            c_round_raw = RocJson.get_number_u64_or(doc, "challenge_round", 0)
            c_lives = cap_u64(RocJson.get_number_u64_or(doc, "challenge_lives", 0), 3)
            c_phase = if c_phase0 == "active" and c_lives == 0 { "lost" } else { c_phase0 }
            c_feedback_raw = RocJson.get_string_or(doc, "challenge_feedback", "")
            c_feedback = if Str.contains(c_feedback_raw, "Buttons:") or Str.contains(c_feedback_raw, "buttons:") or List.len(Str.to_utf8(c_feedback_raw)) > 400 {
                "Restored Moderation Triage set."
            } else {
                c_feedback_raw
            }
            m = {
                boards: if List.is_empty(boards) { init(0).boards } else { boards },
                topics: topics,
                posts: posts,
                polls: polls,
                active_theme: theme_safe,
                audit_log: audits,
                app_results: ars,
                local_only: RocJson.get_bool_or(doc, "local_only", Bool.False),
                events: cap_u64(RocJson.get_number_u64_or(doc, "events", 0), 1000000000),
                last_participant: RocJson.get_number_u64_or(doc, "lp", 0),
                last_payload: RocJson.get_string_or(doc, "pl", ""),
                outcome: RocJson.get_string_or(doc, "outcome", ""),
                stdio_reply: "READY Forums",
                challenge_phase: c_phase,
                challenge_level: if c_phase == "idle" { 0 } else if c_level_raw == 0 { 1 } else { cap_u64(c_level_raw, 20) },
                challenge_round: if c_phase == "idle" { 0 } else if c_phase == "won" { 6 } else if c_round_raw == 0 { 1 } else { cap_u64(c_round_raw, 6) },
                challenge_score: if c_phase == "idle" { 0 } else { cap_u64(RocJson.get_number_u64_or(doc, "challenge_score", 0), 1000000) },
                challenge_banked: if c_phase == "idle" { 0 } else { cap_u64(RocJson.get_number_u64_or(doc, "challenge_banked", 0), 1000000) },
                challenge_lives: if c_phase == "idle" or c_phase == "lost" { 0 } else if c_phase == "won" and c_lives == 0 { 1 } else { c_lives },
                challenge_tries: if c_phase == "idle" { 0 } else if c_phase == "active" { cap_u64(RocJson.get_number_u64_or(doc, "challenge_tries", 0), 2) } else { cap_u64(RocJson.get_number_u64_or(doc, "challenge_tries", 0), 3) },
                challenge_streak: if c_phase == "idle" { 0 } else { cap_u64(RocJson.get_number_u64_or(doc, "challenge_streak", 0), 6) },
                challenge_hints: if c_phase == "idle" { cap_u64(RocJson.get_number_u64_or(doc, "challenge_hints", 0), 3) } else { cap_u64(RocJson.get_number_u64_or(doc, "challenge_hints", 0), 6) },
                challenge_hint_used: if c_phase == "idle" { Bool.False } else { RocJson.get_bool_or(doc, "challenge_hint_used", Bool.False) },
                challenge_feedback: if c_phase == "idle" { "" } else { c_feedback },
                challenge_debt: cap_u64(RocJson.get_number_u64_or(doc, "challenge_debt", 0), 10000),
                challenge_seed: cap_u64(RocJson.get_number_u64_or(doc, "challenge_seed", 0), 1000000),
                challenge_wrongs: cap_u64(RocJson.get_number_u64_or(doc, "challenge_wrongs", 0), 4095),
                refused_caps: [],
            }
            if m.challenge_phase == "idle" {
                { ..m, stdio_reply: "READY Forums Buttons: [Challenge] [Help]" }
            } else {
                { ..m, stdio_reply: challenge_reply(m) }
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
# Seed 1 level-1 correct display positions are 3, 3, 2, 4, 3, 3 (the seed
# rotates the options; seed 0 keeps the legacy rotation). The active button
# row has no dead [Next]; GOAL is declared up front.
expect {
    m0 = stdio_update(init(1), "challenge")
    m1 = stdio_update(m0, "answer 3")
    m2 = stdio_update(m1, "3")
    m3 = stdio_update(m2, "answer 2")
    m4 = stdio_update(m3, "4")
    m5 = stdio_update(m4, "answer 3")
    m6 = stdio_update(m5, "answer 3")
    m0.challenge_phase == "active" and Str.contains(m0.stdio_reply, "GOAL: clear all 6 rounds")
        and Str.contains(m0.stdio_reply, "Buttons: [1] [2] [3] [4] [Hint] [Reset] [Quit] [Help]")
        and !Str.contains(m0.stdio_reply, "[Next]")
        and m6.challenge_phase == "won" and m6.challenge_score == 750 and m6.challenge_lives == 3
        and Str.contains(m6.stdio_reply, "WIN grade S") and Str.contains(view(m6), "[Next]")
        and Str.contains(m6.stdio_reply, "Buttons: [Next] [Challenge] [Reset] [Quit] [Help]")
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
    m1 = stdio_update(m0, "answer 3")
    m2 = stdio_update(m1, "Hint")
    m3 = stdio_update(m2, "hint")
    m4 = stdio_update(m3, "answer 3")
    m5 = stdio_update(m4, "answer 2")
    m6 = stdio_update(m5, "answer 4")
    m7 = stdio_update(m6, "answer 3")
    m8 = stdio_update(m7, "answer 3")
    m9 = stdio_update(m8, "Next")
    m1.challenge_score == 100 and m2.challenge_score == 80 and Str.contains(m2.stdio_reply, "HINT (-20)")
        and !Str.contains(m2.stdio_reply, "[Hint]") and m3.challenge_score == 80 and m8.challenge_phase == "won" and m8.challenge_score == 730
        and Str.contains(m8.stdio_reply, "WIN grade A")
        and m9.challenge_phase == "active" and m9.challenge_level == 2 and m9.challenge_round == 1
        and m9.challenge_score == 730 and m9.challenge_banked == 730 and m9.challenge_lives == 3
}

# Tool and unknown commands are blocked with feedback during a challenge,
# invalid answers cost no life, `reset` replays the level from the banked
# score preserving forum state (it no longer quits), `quit` returns to the
# tools, and idle `quit` still exits the app.
expect {
    m0 = stdio_update(init(1), "topic general Hello")
    m1 = stdio_update(m0, "challenge")
    m2 = stdio_update(m1, "topic general Sneaky")
    m3 = stdio_update(m2, "frobnicate")
    m4 = stdio_update(m3, "answer 9")
    m5 = stdio_update(m4, "answer 1")
    m6 = stdio_update(m5, "reset")
    m7 = stdio_update(m6, "quit")
    m8 = stdio_update(m7, "topic general Back")
    List.len(m0.topics) == 1 and List.len(m2.topics) == 1 and Str.contains(m2.stdio_reply, "Blocked")
        and Str.contains(m3.stdio_reply, "Blocked") and m4.challenge_lives == 3
        and Str.contains(m4.stdio_reply, "Invalid answer") and m5.challenge_lives == 2
        and m6.challenge_phase == "active" and m6.challenge_round == 1 and m6.challenge_lives == 3
        and m6.challenge_score == 0 and List.len(m6.topics) == 1
        and m7.challenge_phase == "idle" and List.len(m8.topics) == 2
        and stdio_update(m8, "quit").stdio_reply == "BYE"
}

# Button labels parse verbatim (brackets/case), challenge state round-trips
# through snapshot/restore, and idle snapshots stay legacy byte-identical.
expect {
    m0 = stdio_update(init(1), "[Challenge]")
    m1 = stdio_update(m0, "[3]")
    restored = restore(snapshot(m1))
    m0.challenge_phase == "active" and m1.challenge_round == 2 and m1.challenge_score == 100
        and Str.contains(snapshot(m1), "challenge_phase")
        and restored.challenge_phase == "active" and restored.challenge_round == 2 and restored.challenge_score == 100
        and snapshot(restored) == snapshot(m1)
        and !Str.contains(snapshot(init(1)), "challenge_phase")
        and snapshot(restore(snapshot(init(1)))) == snapshot(init(1))
        and !Str.contains(snapshot(init(0)), "challenge_")
        and snapshot(restore(snapshot(init(0)))) == snapshot(init(0))
}

# Idle controls give feedback instead of silence; the idle view declares
# GOAL + [Challenge] [Help], while the active view carries HUD + button row.
expect {
    idle_hint = stdio_update(init(1), "hint")
    idle_next = stdio_update(init(1), "next")
    help = stdio_update(init(1), "help")
    active = stdio_update(init(1), "challenge")
    Str.contains(idle_hint.stdio_reply, "No challenge") and Str.contains(idle_next.stdio_reply, "No challenge")
        and Str.contains(help.stdio_reply, "challenge") and Str.contains(view(init(1)), "Moderation Triage")
        and Str.contains(view(init(1)), "GOAL: Moderation Triage")
        and Str.contains(view(init(1)), "Buttons: [Challenge] [Help]")
        and Str.contains(view(active), "CHALLENGE level=1")
        and Str.contains(view(active), "Buttons: [1] [2] [3] [4] [Hint] [Reset] [Quit] [Help]")
}

# Extra words, empty input, out-of-range picks and `undo` are loud ERRORs
# that consume nothing; aliases canonicalise before recording.
expect {
    m0 = stdio_update(init(1), "challenge")
    a = stdio_update(m0, "answer 3 please")
    b = stdio_update(m0, "hint please")
    c = stdio_update(m0, "3 please")
    d = stdio_update(m0, "")
    e = stdio_update(m0, "undo")
    f = stdio_update(m0, "answer")
    g = stdio_update(m0, "answer five")
    h = stdio_update(m0, "0")
    i = stdio_update(m0, "ANSWER three")
    k = stdio_update(m0, "[3]")
    Str.contains(a.stdio_reply, "ERROR: unexpected extra words") and a.challenge_round == 1 and a.challenge_lives == 3
        and Str.contains(b.stdio_reply, "ERROR") and b.challenge_hints == 0 and b.challenge_debt == 0
        and Str.contains(c.stdio_reply, "ERROR") and c.challenge_score == 0
        and Str.contains(d.stdio_reply, "ERROR: empty command") and d.challenge_lives == 3
        and Str.contains(e.stdio_reply, "picks are final") and e.challenge_lives == 3 and e.challenge_score == 0
        and Str.contains(f.stdio_reply, "Invalid answer") and Str.contains(g.stdio_reply, "Invalid answer")
        and Str.contains(h.stdio_reply, "Invalid answer") and h.challenge_lives == 3
        and i.challenge_round == 2 and i.challenge_score == 100 and i.last_payload == "answer 3"
        and k.challenge_score == 100 and k.last_payload == "answer 3"
        and Str.contains(stdio_update(init(1), "quit please").stdio_reply, "ERROR")
        and Str.contains(stdio_update(init(1), "help please").stdio_reply, "ERROR")
}

# A hint at score 0 is debt, not free: it survives reset, quit and
# snapshot/restore, and is repaid from the next points earned.
expect {
    m0 = stdio_update(init(1), "challenge")
    m1 = stdio_update(m0, "hint")
    m2 = stdio_update(m1, "reset")
    m3 = stdio_update(m2, "answer 3")
    q1 = stdio_update(m0, "hint")
    q2 = stdio_update(q1, "quit")
    restored = restore(snapshot(q2))
    q3 = stdio_update(restored, "challenge")
    q4 = stdio_update(q3, "answer 3")
    m1.challenge_score == 0 and m1.challenge_debt == 20 and m1.challenge_hints == 1
        and Str.contains(m1.stdio_reply, "+20 debt") and !Str.contains(m1.stdio_reply, "[Hint]")
        and m2.challenge_phase == "active" and m2.challenge_round == 1 and m2.challenge_debt == 20 and m2.challenge_hints == 1
        and m3.challenge_score == 80 and m3.challenge_debt == 0 and Str.contains(m3.stdio_reply, "hint debt")
        and q2.challenge_phase == "idle" and q2.challenge_debt == 20 and Str.contains(snapshot(q2), "challenge_debt")
        and restored.challenge_debt == 20 and restored.challenge_seed == 1
        and q3.challenge_debt == 20 and q4.challenge_score == 80 and q4.challenge_debt == 0
}

# Hints are capped at 3 per level: the 4th is a loud no-charge ERROR and
# the [Hint] button disappears.
expect {
    m0 = stdio_update(init(1), "challenge")
    m1 = stdio_update(m0, "hint")
    m2 = stdio_update(m1, "answer 3")
    m3 = stdio_update(m2, "hint")
    m4 = stdio_update(m3, "answer 3")
    m5 = stdio_update(m4, "hint")
    m6 = stdio_update(m5, "answer 2")
    m7 = stdio_update(m6, "hint")
    m2.challenge_score == 80 and m4.challenge_score == 170 and m6.challenge_score == 270
        and m6.challenge_hints == 3 and Str.contains(m7.stdio_reply, "hint cap reached")
        and m7.challenge_score == 270 and m7.challenge_hints == 3 and m7.challenge_round == 4
        and !Str.contains(m7.stdio_reply, "[Hint]")
}

# Losing then `next` retries the same level, but hints used, hint debt
# and wrong-pick decay carry over (no hint/debt/decay farming through the
# retry): the three wrong picks on round 1 decay its retry points to the
# 30 tier (100 -> 60 -> 30), and the 20 hint debt is repaid from them,
# so the correct retry pick nets 30 - 20 = 10, not 100 - 20 = 80.
expect {
    m0 = stdio_update(init(1), "challenge")
    m1 = stdio_update(m0, "hint")
    m2 = stdio_update(m1, "answer 1")
    m3 = stdio_update(m2, "answer 1")
    m4 = stdio_update(m3, "answer 1")
    m5 = stdio_update(m4, "next")
    m6 = stdio_update(m5, "answer 3")
    m4.challenge_phase == "lost" and m4.challenge_debt == 20 and m4.challenge_hints == 1
        and m4.challenge_wrongs == 3
        and m5.challenge_phase == "active" and m5.challenge_level == 1 and m5.challenge_lives == 3
        and m5.challenge_score == 0 and m5.challenge_debt == 20 and m5.challenge_hints == 1
        and m5.challenge_wrongs == 3
        and m6.challenge_score == 10 and m6.challenge_debt == 0 and m6.challenge_wrongs == 3
}

# Winning then `next` escalates for real (level-2 hints cost 30); `reset`
# on a won set replays the level from the banked score.
expect {
    m0 = stdio_update(init(1), "challenge")
    m1 = stdio_update(m0, "answer 3")
    m2 = stdio_update(m1, "answer 3")
    m3 = stdio_update(m2, "answer 2")
    m4 = stdio_update(m3, "answer 4")
    m5 = stdio_update(m4, "answer 3")
    m6 = stdio_update(m5, "answer 3")
    m7 = stdio_update(m6, "next")
    m8 = stdio_update(m7, "hint")
    r1 = stdio_update(m6, "reset")
    m6.challenge_phase == "won" and m7.challenge_level == 2 and m7.challenge_banked == 750
        and m8.challenge_score == 720 and Str.contains(m8.stdio_reply, "HINT (-30)")
        and r1.challenge_phase == "active" and r1.challenge_level == 1 and r1.challenge_score == 0
        and r1.challenge_banked == 0 and r1.challenge_lives == 3
}

# The seed rotates the option order, forged snapshots are bounded and
# sanitised, and legacy snapshots (no debt/seed fields) still restore with
# the legacy rotation.
expect {
    s1 = stdio_update(init(1), "challenge")
    s2 = stdio_update(init(2), "challenge")
    forged = restore("{\"v\":\"BB1\",\"events\":0,\"lp\":0,\"pl\":\"\",\"theme\":\"default\",\"outcome\":\"x\",\"boards\":[],\"topics\":[],\"posts\":[],\"audit_log\":[],\"app_results\":[],\"challenge_phase\":\"active\",\"challenge_level\":999999,\"challenge_round\":99,\"challenge_score\":999999999,\"challenge_banked\":999999999,\"challenge_lives\":99,\"challenge_tries\":99,\"challenge_streak\":99,\"challenge_hints\":99,\"challenge_hint_used\":false,\"challenge_feedback\":\"Buttons: [Fake]\",\"challenge_debt\":999999,\"challenge_seed\":999999999}")
    dead = restore("{\"v\":\"BB1\",\"events\":0,\"lp\":0,\"pl\":\"\",\"theme\":\"default\",\"outcome\":\"x\",\"boards\":[],\"topics\":[],\"posts\":[],\"audit_log\":[],\"app_results\":[],\"challenge_phase\":\"active\",\"challenge_level\":1,\"challenge_round\":2,\"challenge_score\":0,\"challenge_banked\":0,\"challenge_lives\":0,\"challenge_tries\":0,\"challenge_streak\":0,\"challenge_hints\":0,\"challenge_hint_used\":false,\"challenge_feedback\":\"hi\"}")
    legacy_active = restore("{\"v\":\"BB1\",\"events\":0,\"lp\":0,\"pl\":\"\",\"theme\":\"default\",\"outcome\":\"x\",\"boards\":[{\"id\":\"general\",\"name\":\"General\",\"parent\":\"\"}],\"topics\":[],\"posts\":[],\"audit_log\":[],\"app_results\":[],\"challenge_phase\":\"active\",\"challenge_level\":1,\"challenge_round\":1,\"challenge_score\":0,\"challenge_banked\":0,\"challenge_lives\":3,\"challenge_tries\":0,\"challenge_streak\":0,\"challenge_hints\":0,\"challenge_hint_used\":false,\"challenge_feedback\":\"legacy\"}")
    legacy_idle = "{\"v\":\"BB1\",\"events\":0,\"lp\":0,\"pl\":\"\",\"theme\":\"default\",\"outcome\":\"init\",\"boards\":[{\"id\":\"general\",\"name\":\"General\",\"parent\":\"\"}],\"topics\":[],\"posts\":[],\"audit_log\":[],\"app_results\":[]}"
    Str.contains(s1.stdio_reply, "1) Apply it as a theme") and Str.contains(s2.stdio_reply, "1) Pin the topic")
        and stdio_update(s2, "answer 2").challenge_score == 100
        and stdio_update(s1, "answer 2").challenge_lives == 2
        and forged.challenge_level == 20 and forged.challenge_round == 6 and forged.challenge_score == 1000000
        and forged.challenge_banked == 1000000 and forged.challenge_lives == 3 and forged.challenge_tries == 2
        and forged.challenge_streak == 6 and forged.challenge_hints == 6 and forged.challenge_debt == 10000
        and forged.challenge_seed == 1000000 and !Str.contains(snapshot(forged), "[Fake]")
        and dead.challenge_phase == "lost"
        and legacy_active.challenge_seed == 0 and legacy_active.challenge_debt == 0
        and stdio_update(legacy_active, "answer 4").challenge_score == 100
        and snapshot(restore(legacy_idle)) == legacy_idle
}

# The JSON challenge route applies the same validation; unknown kinds and
# forum kinds during a set are loud, never silent.
expect {
    m0 = update(init(1), 1, "{\"kind\":\"challenge\",\"command\":\"challenge\"}")
    m1 = update(m0, 1, "{\"kind\":\"challenge\",\"command\":\"answer 3 please\"}")
    m2 = update(m1, 1, "{\"kind\":\"challenge\",\"command\":\"[3]\"}")
    m3 = update(m2, 1, "{\"kind\":\"topic\",\"id\":\"t\",\"board\":\"general\",\"title\":\"Sneaky\"}")
    bad = update(init(1), 1, "{\"kind\":\"frobnicate\"}")
    m0.challenge_phase == "active" and Str.contains(m1.stdio_reply, "ERROR") and m1.challenge_round == 1
        and m2.challenge_round == 2 and m2.challenge_score == 100
        and Str.contains(m3.stdio_reply, "Blocked") and List.len(m3.topics) == 0
        and bad.outcome == "bad_args" and Str.contains(bad.stdio_reply, "ERR: unknown kind")
}

# Reset/quit/restart cannot refund wrong-pick decay or grade: a wrong pick,
# then reset, then the correct pick pays the decayed 60 (not 100), the
# eventual WIN grades B (not S), and quit + challenge carries the decay.
expect {
    m0 = stdio_update(init(1), "challenge")
    m1 = stdio_update(m0, "answer 1")
    m2 = stdio_update(m1, "reset")
    m3 = stdio_update(m2, "answer 3")
    m4 = stdio_update(m3, "answer 3")
    m5 = stdio_update(m4, "answer 2")
    m6 = stdio_update(m5, "answer 4")
    m7 = stdio_update(m6, "answer 3")
    m8 = stdio_update(m7, "answer 3")
    q1 = stdio_update(m2, "quit")
    q2 = stdio_update(restore(snapshot(q1)), "challenge")
    q3 = stdio_update(q2, "answer 3")
    m1.challenge_lives == 2 and m2.challenge_lives == 3 and m2.challenge_wrongs == 1
        and m3.challenge_score == 60 and m8.challenge_phase == "won" and m8.challenge_score == 710
        and Str.contains(m8.stdio_reply, "WIN grade B")
        and q1.challenge_phase == "idle" and q1.challenge_wrongs == 1
        and q2.challenge_wrongs == 1 and q3.challenge_score == 60
}

# A hint paid from banked score is not refunded by reset, and hints used
# survive quit + snapshot/restore + restart (no hint-cap farming); only
# banking a WIN refreshes the cap. The level-2 hint costs 30, so it takes
# both score and banked from 750 to 720 and reset replays from 720.
expect {
    m0 = stdio_update(init(1), "challenge")
    m1 = stdio_update(m0, "answer 3")
    m2 = stdio_update(m1, "answer 3")
    m3 = stdio_update(m2, "answer 2")
    m4 = stdio_update(m3, "answer 4")
    m5 = stdio_update(m4, "answer 3")
    m6 = stdio_update(m5, "answer 3")
    n1 = stdio_update(m6, "next")
    h1 = stdio_update(n1, "hint")
    r1 = stdio_update(h1, "reset")
    q1 = stdio_update(r1, "quit")
    restored = restore(snapshot(q1))
    c1 = stdio_update(restored, "challenge")
    m6.challenge_phase == "won" and n1.challenge_banked == 750 and n1.challenge_hints == 0
        and h1.challenge_score == 720 and h1.challenge_banked == 720 and h1.challenge_hints == 1
        and r1.challenge_score == 720 and r1.challenge_banked == 720 and r1.challenge_level == 2
        and r1.challenge_hints == 1
        and q1.challenge_phase == "idle" and q1.challenge_hints == 1
        and restored.challenge_hints == 1 and c1.challenge_hints == 1 and c1.challenge_level == 1
}

# Level 2 is a fresh question set (set B), winnable to completion for the
# level-bonus score; level 3 rotates to set C. Memorised level-1 answers
# (3,3,2,4,3,3) do not clear level 2.
expect {
    m0 = stdio_update(init(1), "challenge")
    m1 = stdio_update(m0, "answer 3")
    m2 = stdio_update(m1, "answer 3")
    m3 = stdio_update(m2, "answer 2")
    m4 = stdio_update(m3, "answer 4")
    m5 = stdio_update(m4, "answer 3")
    m6 = stdio_update(m5, "answer 3")
    n1 = stdio_update(m6, "next")
    b1 = stdio_update(n1, "answer 3")
    b2 = stdio_update(b1, "answer 4")
    b3 = stdio_update(b2, "answer 2")
    b4 = stdio_update(b3, "answer 3")
    b5 = stdio_update(b4, "answer 1")
    b6 = stdio_update(b5, "answer 3")
    n2 = stdio_update(b6, "next")
    c1 = stdio_update(n2, "answer 4")
    Str.contains(n1.stdio_reply, "Compromised regular")
        and b6.challenge_phase == "won" and b6.challenge_level == 2 and b6.challenge_score == 1650
        and Str.contains(b6.stdio_reply, "WIN grade S")
        and n2.challenge_level == 3 and Str.contains(n2.stdio_reply, "Spam in a poll topic")
        and c1.challenge_round == 2 and c1.challenge_score == 1800
}

# Domain hardening: uppercase executable themes are refused, out-of-range
# poll votes and bogus/missing-target moderation change nothing (no audit
# entry), polls survive snapshot/restore, and tool replies declare Buttons.
expect {
    t1 = update(init(1), 1, "{\"kind\":\"theme\",\"name\":\"<SCRIPT>alert(1)</SCRIPT>\",\"tokens\":\"x\"}")
    p1 = update(init(1), 1, "{\"kind\":\"poll\",\"topic_id\":\"top-1\",\"question\":\"Best?\",\"options\":[\"a\",\"b\"]}")
    p2 = update(p1, 1, "{\"kind\":\"vote\",\"poll_id\":\"poll-1\",\"option\":1}")
    p3 = update(p2, 1, "{\"kind\":\"vote\",\"poll_id\":\"poll-1\",\"option\":9}")
    restored = restore(snapshot(p2))
    bad_mod = update(init(1), 1, "{\"kind\":\"moderate\",\"topic_id\":\"top-1\",\"post_id\":\"p1\",\"action\":\"explode\",\"moderator\":\"mod\",\"role\":\"moderator\"}")
    missing_mod = update(init(1), 1, "{\"kind\":\"moderate\",\"topic_id\":\"top-1\",\"post_id\":\"nope\",\"action\":\"hide\",\"moderator\":\"mod\",\"role\":\"moderator\"}")
    board_reply = stdio_update(init(1), "board announcements")
    t1.outcome == "refused-executable-theme" and t1.active_theme == "default"
        and p2.outcome == "voted" and p3.outcome == "bad_args"
        and List.len(restored.polls) == 1 and snapshot(restored) == snapshot(p2)
        and Str.contains(snapshot(p2), "\"votes\":1")
        and bad_mod.outcome == "bad_args" and List.len(bad_mod.audit_log) == 0
        and missing_mod.outcome == "not-found" and List.len(missing_mod.audit_log) == 0
        and Str.contains(board_reply.stdio_reply, "Buttons: [Challenge] [Help]")
}

# The reserved launch uses the normal seed-zero rules without live inputs.
expect {
    live_start = init(0)
    local_start = init(18446744073709551615)
    join_event = "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":7,\"name\":\"Ann\"}}"
    played = update(local_start, 1, "board announcements")
    saved = snapshot(played)
    loaded = restore(saved)
    local_start == { ..live_start, local_only: Bool.True }
    and wants(live_start) == "{\"v\":1,\"subscribe\":[\"boards\"],\"requests\":[]}"
    and wants(restore(snapshot(live_start))) == wants(live_start)
    and !(Str.contains(snapshot(live_start), "local_only"))
    and wants(local_start) == "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
    and update(local_start, 0, join_event) == local_start
    and wants(played) == wants(local_start)
    and wants(loaded) == wants(local_start)
    and snapshot(loaded) == saved
    and records(loaded) == records(played)
    and List.len(loaded.boards) == 2
}

# --- Shared SocialApi, Primitives & Transclude integration ------------------

thread_uri : Str -> Str
thread_uri = |id| SocialApi.ref_uri(SocialApi.Surface.Forums, "thread", id)

extract_thread_refs : Str -> List(Str)
extract_thread_refs = |text| Primitives.extract_refs(text)

forums_transclude_refs : Model -> List(Str)
forums_transclude_refs = |model| {
    topic_texts = List.map(model.topics, |t| t.body)
    post_texts = List.map(List.keep_if(model.posts, |p| !p.hidden), |p| p.body)
    List.fold(List.concat(topic_texts, post_texts), [], |acc, txt| {
        match Transclude.parse_directives(txt) {
            Ok(dirs) => List.concat(acc, List.map(dirs, |d| d.target))
            Err(_) => acc
        }
    })
}

expect {
    u = thread_uri("t-1")
    m0 = stdio_init(0)
    m1 = stdio_update(stdio_update(m0, "board general General"), "topic general Welcome See @ref(target=\"${u}\")")
    rec = records(m1)
    u == "id.forums/v1:thread:t-1"
        and Primitives.canonicalize_uri("id.phpbb/v1:thread:t-1") == u
        and extract_thread_refs("See [[note:spec]]") == ["note:spec"]
        and Str.contains(rec, "\"transclude_refs\":")
}

# OptionalCap runtime refusal degrades cleanly: refused cap is dropped from wants and app keeps working.
expect {
    base = init(1)
    refused = update(base, 1, "{\"cap\":\"subscription\",\"spec\":\"boards\",\"ok\":false,\"error\":\"cap_denied\"}")
    after_help = update(refused, 1, "help")
    granted = update(refused, 1, "{\"cap\":\"subscription\",\"spec\":\"boards\",\"ok\":true}")
    OptionalCap.is_refused(refused.refused_caps, "boards")
        and !Str.contains(wants(refused), "boards")
        and view(refused) != ""
        and view(after_help) != ""
        and !OptionalCap.is_refused(granted.refused_caps, "boards")
}
