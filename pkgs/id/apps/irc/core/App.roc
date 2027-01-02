import primitives.Primitives
import social_api.SocialApi
import transclude.Transclude
import lib.Line
import lib.RocJson
import lib.Ui
import layout.Layout
import lib.RocText
import primitives.OptionalCap

## Multi-channel Chat.
##
## Features:
## - Multi-channel rooms with topics, presence rosters, and unread counters.
## - Slash commands: `/join`, `/msg`, `/say`, `/nick`, `/me`, `/topic`, `/list`,
##   `/hist`, `/quit`.
## - D3 link support (`reply`, `quote`, `attach`) with explicit refusal of
##   `supersede` per D3 section 8.
## - Composable `id-layout` sidebar + chat layout adapting to viewport size.
## - Escape-free `roc-stdio` line protocol preserving multi-segment UTF-8.
## - Opt-in `challenge` mode: 6 escalating IRC protocol rounds derived from
##   this app's own commands/logic (port 6667, `/join` unread clearing,
##   `/msg` vs `/say`, `/nick` + `/me`, `supersede` refusal, reply targets),
##   3 lives, `hint` -25 once/round, streak scoring, win at 4/6 with grade,
##   `next` banks the score into a harder run. Chat behaviour is untouched
##   while the challenge is off; state rides in the additive `game` field.

Channel : {
    name : Str,
    topic : Str,
    unread : U64,
    members : List(Str),
}

ChatMsg : {
    id : Str,
    channel : Str,
    author : Str,
    text : Str,
    kind : Str,
    link_verb : Str,
    link_target : Str,
}

Model : {
    local_only : Bool,
    refused_caps : List(Str),
    channels : List(Channel),
    active_channel : Str,
    nick : Str,
    messages : List(ChatMsg),
    events : U64,
    last_participant : U64,
    last_payload : Str,
    outcome : Str,
    stdio_reply : Str,
    game : Str,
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
init = |seed| {
    local_only: seed == 18446744073709551615,
    refused_caps: [],
    channels: [
        { name: "#lobby", topic: "Welcome to Chat", unread: 0, members: ["guest"] },
        { name: "#general", topic: "General discussion", unread: 0, members: [] },
    ],
    active_channel: "#lobby",
    nick: "guest",
    messages: [],
    events: 0,
    last_participant: 0,
    last_payload: "",
    outcome: "init",
    stdio_reply: "READY Chat channel=#lobby nick=guest",
    game: "",
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

# --- WASM / World update ---------------------------------------------------

update : Model, U64, Str -> Model
update = |model, pid, ev| {
    base = {
        ..model,
        events: model.events + 1,
        last_participant: pid,
        last_payload: ev,
    }
    if model.local_only and pid == 0 {
        model
    } else if pid == 0 {
        cap_res = OptionalCap.handle_cap_event(model.refused_caps, ev)
        if cap_res.handled {
            { ..model, refused_caps: cap_res.refused_caps, outcome: cap_res.notice }
        } else {
            b0 = if cap_res.refused_caps != model.refused_caps {
                { ..base, refused_caps: cap_res.refused_caps }
            } else {
                base
            }
            handle_host_event(b0, ev)
        }
    } else {
        match RocJson.decode(ev) {
            Ok(doc) => apply_json_cmd(base, doc)
            Err(_) => apply_line_cmd(base, ev)
        }
    }
}

handle_host_event : Model, Str -> Model
handle_host_event = |model, ev| match RocJson.decode(ev) {
    Err(_) => model
    Ok(doc) =>
        if RocJson.get_string_or(doc, "cap", "") == "players" and RocJson.get_string_or(doc, "event", "") == "joined" {
            pname = RocJson.get_string_or(RocJson.get_or_null(doc, "participant"), "name", "")
            if pname == "" {
                model
            } else {
                add_member(model, model.active_channel, pname)
            }
        } else {
            model
        }
}

apply_json_cmd : Model, RocJson -> Model
apply_json_cmd = |model, doc| {
    chan_raw = RocJson.get_string_or(doc, "channel", "")
    chan = if chan_raw == "" { model.active_channel } else { chan_raw }
    author_raw = RocJson.get_string_or(doc, "author", "")
    author = if author_raw == "" { model.nick } else { author_raw }
    text = RocJson.get_string_or(doc, "text", "")
    link = RocJson.get_or_null(doc, "link")
    verb = RocJson.get_string_or(link, "verb", "")
    target = RocJson.get_string_or(link, "target", "")
    # Bare choices parse as JSON numbers in the browser.
    payload = model.last_payload
    if model.game != "" and (payload == "1" or payload == "2" or payload == "3" or payload == "4") {
        apply_line_cmd(model, payload)
    } else if verb == "supersede" {
        { ..model, outcome: "refused-supersede" }
    } else if text != "" {
        if Str.starts_with(text, "/") {
            apply_line_cmd(model, text)
        } else if verb == "reply" and !known_message(model, target) {
            { ..model, outcome: "reply-target-missing" }
        } else {
            m1 = ensure_channel(model, chan, author)
            append_msg(m1, chan, author, text, "say", verb, target)
        }
    } else {
        model
    }
}

stdio_update : Model, Str -> Model
stdio_update = |model, raw_line| {
    base = {
        ..model,
        events: model.events + 1,
        last_payload: raw_line,
    }
    apply_line_cmd(base, raw_line)
}

stdio_view : Model -> Str
stdio_view = |model| Line.format_line(model.stdio_reply)

apply_line_cmd : Model, Str -> Model
apply_line_cmd = |model, raw_line| {
    cmd = Line.parse_line(raw_line)
    # Challenge commands are intercepted before the chat dispatch below.
    # `challenge`/`answer`/`hint`/`next` are new commands; bare `1`-`4`,
    # `help`, and `quit` are only intercepted while a game is running, so
    # existing chat behaviour is untouched when the game is off.
    if cmd.command == "challenge" or cmd.command == "answer" or cmd.command == "hint" or cmd.command == "next" or (model.game != "" and (cmd.command == "quit" or cmd.command == "help" or cmd.command == "1" or cmd.command == "2" or cmd.command == "3" or cmd.command == "4")) {
        apply_challenge_cmd(model, cmd.command, cmd.raw)
    } else {
    match cmd.command {
        "" => model
        "quit" => { ..model, outcome: "quit", stdio_reply: "BYE" }
        "reset" => { ..init(0), outcome: "reset", stdio_reply: "OK reset" }
        "clear" => { ..init(0), outcome: "reset", stdio_reply: "OK reset" }
        "join" => {
            target = first_word_of(RocText.split_first_word(cmd.raw).rest)
            if target == "" {
                { ..model, outcome: "bad_args", stdio_reply: "ERR: missing_channel" }
            } else {
                m1 = ensure_channel(model, target, model.nick)
                m2 = clear_unread(m1, target)
                { ..m2, active_channel: target, outcome: "joined", stdio_reply: "JOINED ${target}" }
            }
        }
        "say" => {
            body = RocText.split_first_word(cmd.raw).rest
            if body == "" {
                { ..model, outcome: "bad_args", stdio_reply: "ERR: empty_message" }
            } else {
                m1 = append_msg(model, model.active_channel, model.nick, body, "say", "", "")
                { ..m1, outcome: "sent", stdio_reply: "MSG ${model.active_channel} ${body}" }
            }
        }
        "msg" => {
            rest = RocText.split_first_word(cmd.raw).rest
            sp = RocText.split_first_word(rest)
            if sp.first == "" or sp.rest == "" {
                { ..model, outcome: "bad_args", stdio_reply: "ERR: usage /msg <channel> <text>" }
            } else {
                m1 = ensure_channel(model, sp.first, model.nick)
                m2 = append_msg(m1, sp.first, model.nick, sp.rest, "msg", "", "")
                { ..m2, outcome: "sent", stdio_reply: "MSG ${sp.first} ${sp.rest}" }
            }
        }
        "nick" => {
            next_nick = first_word_of(RocText.split_first_word(cmd.raw).rest)
            if next_nick == "" {
                { ..model, outcome: "bad_args", stdio_reply: "ERR: missing_nick" }
            } else {
                { ..model, nick: next_nick, outcome: "nick", stdio_reply: "NICK ${next_nick}" }
            }
        }
        "me" => {
            act = RocText.split_first_word(cmd.raw).rest
            if act == "" {
                { ..model, outcome: "bad_args", stdio_reply: "ERR: empty_action" }
            } else {
                m1 = append_msg(model, model.active_channel, model.nick, act, "action", "", "")
                { ..m1, outcome: "action", stdio_reply: "ACTION ${model.active_channel} * ${model.nick} ${act}" }
            }
        }
        "topic" => {
            t = RocText.split_first_word(cmd.raw).rest
            chans = List.map(model.channels, |c| if c.name == model.active_channel { { ..c, topic: t } } else { c })
            { ..model, channels: chans, outcome: "topic", stdio_reply: "TOPIC ${model.active_channel} ${t}" }
        }
        "list" => {
            summary = Str.join_with(
                List.map(model.channels, |c| "${c.name}(unread=${U64.to_str(c.unread)})"),
                " ",
            )
            { ..model, outcome: "listed", stdio_reply: "CHANNELS ${summary}" }
        }
        "hist" => {
            chan_msgs = List.keep_if(model.messages, |m| m.channel == model.active_channel)
            { ..model, outcome: "history", stdio_reply: "HIST count=${U64.to_str(List.len(chan_msgs))}" }
        }
        "reply" => {
            rest = RocText.split_first_word(cmd.raw).rest
            sp = RocText.split_first_word(rest)
            if sp.first == "" or sp.rest == "" {
                { ..model, outcome: "bad_args", stdio_reply: "ERR: usage /reply <target_id> <text>" }
            } else if !known_message(model, sp.first) {
                { ..model, outcome: "reply-target-missing", stdio_reply: "ERR: reply_target_not_found" }
            } else {
                m1 = append_msg(model, model.active_channel, model.nick, sp.rest, "say", "reply", sp.first)
                { ..m1, outcome: "replied", stdio_reply: "REPLY ${model.active_channel} ->${sp.first} ${sp.rest}" }
            }
        }
        "help" => {
            ..model,
            outcome: "help",
            stdio_reply: "COMMANDS: /join /say /msg /nick /me /topic /list /hist /reply /quit",
        }
        _ => { ..model, outcome: "unknown", stdio_reply: "ERR: unknown_command" }
    }
    }
}

# --- Challenge mode --------------------------------------------------------
#
# Additive game state in Model.game: "" when off, otherwise pipe-encoded
# "run|round|score|lives|streak|correct|hint_used|over" (round is the
# 0-based next question, 6 once all rounds are answered). Legacy snapshots
# without a game field restore game="" and behave exactly as before.
# Rules: 6 escalating rounds, 3 lives (wrong = -1 life and advance),
# hint costs 25 once per round (score floors at 0), correct answers score
# (100 + round*25 + streak*10) * run, win at >=4/6 with an S/A/B/C grade,
# DANGER shown on the last life, and `next` after game over banks the
# score into a harder run (fewer lives, rotated choices, scaled points).

GameState : {
    run : U64,
    round : U64,
    score : U64,
    lives : U64,
    streak : U64,
    correct : U64,
    hint_used : U64,
    over : U64,
}

ChallengeQuestion : {
    prompt : Str,
    choices : List(Str),
    correct : U64,
    hint : Str,
}

encode_game : GameState -> Str
encode_game = |gs| "${U64.to_str(gs.run)}|${U64.to_str(gs.round)}|${U64.to_str(gs.score)}|${U64.to_str(gs.lives)}|${U64.to_str(gs.streak)}|${U64.to_str(gs.correct)}|${U64.to_str(gs.hint_used)}|${U64.to_str(gs.over)}"

game_part : List(Str), U64 -> U64
game_part = |parts, idx| match U64.from_str(List.get(parts, idx) ?? "0") {
    Ok(n) => n
    Err(_) => 0
}

valid_game : Str -> Bool
valid_game = |text| {
    parts = Str.split_on(text, "|")
    numeric = List.fold(parts, 0.U64, |acc, p| match U64.from_str(p) {
        Ok(_) => acc + 1
        Err(_) => acc
    })
    gs = parse_game(text)
    List.len(parts) == 8 and numeric == 8 and encode_game(gs) == text
    and gs.run <= 1000000000 and gs.score <= 9000000000000000000 and gs.streak <= 6
}

parse_game : Str -> GameState
parse_game = |text| {
    parts = Str.split_on(text, "|")
    run_raw = game_part(parts, 0)
    round_raw = game_part(parts, 1)
    lives_raw = game_part(parts, 3)
    correct_raw = game_part(parts, 5)
    hint_raw = game_part(parts, 6)
    over_raw = game_part(parts, 7)
    {
        run: if run_raw == 0 { 1 } else { run_raw },
        round: if round_raw > 6 { 6 } else { round_raw },
        score: game_part(parts, 2),
        lives: if lives_raw > 3 { 3 } else { lives_raw },
        streak: game_part(parts, 4),
        correct: if correct_raw > 6 { 6 } else { correct_raw },
        hint_used: if hint_raw > 1 { 1 } else { hint_raw },
        over: if over_raw > 1 { 1 } else { over_raw },
    }
}

mod4 : U64 -> U64
mod4 = |n| n % 4

lives_for_run : U64 -> U64
lives_for_run = |run| if run >= 3 { 1 } else { 4 - run }

question_for : U64 -> ChallengeQuestion
question_for = |round|
    if round == 0 {
        {
            prompt: "What is the default plain-text IRC port?",
            choices: ["1965", "6667", "70", "23"],
            correct: 2,
            hint: "1965 is Gemini, 70 is Gopher, 23 is Telnet; IRC plain text is six-six-six-seven (TLS is usually 6697).",
        }
    } else if round == 1 {
        {
            prompt: "#general shows unread=3. Which command switches to it and clears its unread counter to 0?",
            choices: ["/join #general", "/msg #general hi", "/hist", "/topic general"],
            correct: 1,
            hint: "Joining sets the active channel and runs the unread-clearing step for that channel.",
        }
    } else if round == 2 {
        {
            prompt: "You are in #lobby and want to post ping to #general without switching the active channel, so #general unread rises. Which command?",
            choices: ["/say ping", "/nick ping", "/msg #general ping", "/me ping"],
            correct: 3,
            hint: "One command takes a target channel then text; appending to a non-active channel bumps its unread.",
        }
    } else if round == 3 {
        {
            prompt: "After /nick alice, you send /me waves in #lobby. How is it stored and rendered?",
            choices: ["<alice> waves, kind=say", "ACTION #general * alice waves", "* guest waves, kind=action", "* alice waves, kind=action"],
            correct: 4,
            hint: "/me appends an action-kind message in the active channel, rendered with a star prefix and your current nick.",
        }
    } else if round == 4 {
        {
            prompt: "A JSON message arrives with link verb supersede targeting msg-1. What does this app do?",
            choices: ["Replaces msg-1 in place", "Refuses it: outcome refused-supersede, no message appended", "Appends it as a quote link", "Deletes msg-1 and appends the new text"],
            correct: 2,
            hint: "D3 section 8: reply, quote, and attach are supported, but one verb is explicitly refused before anything is appended.",
        }
    } else {
        {
            prompt: "Only msg-1 exists. You send /reply msg-99 hi. What happens?",
            choices: ["Appends a reply linked to msg-99", "Creates msg-99, then replies to it", "ERR reply_target_not_found and messages are unchanged", "Posts hi to #general instead"],
            correct: 3,
            hint: "The reply target must be a known message id; the check runs before appending.",
        }
    }

displayed_choice : GameState, ChallengeQuestion, U64 -> Str
displayed_choice = |gs, q, slot| {
    idx_raw = slot + mod4(gs.run - 1)
    idx = if idx_raw >= 4 { idx_raw - 4 } else { idx_raw }
    List.get(q.choices, idx) ?? ""
}

correct_display : GameState, ChallengeQuestion -> U64
correct_display = |gs, q| {
    rot = mod4(gs.run - 1)
    base = q.correct - 1
    shown = if base >= rot { base - rot } else { base + 4 - rot }
    shown + 1
}

hud_text : GameState -> Str
hud_text = |gs| {
    danger = if gs.lives == 1 and gs.over == 0 { " DANGER last life!" } else { "" }
    round_disp = if gs.round >= 6 { 6 } else { gs.round + 1 }
    "HUD run=${U64.to_str(gs.run)} round=${U64.to_str(round_disp)}/6 score=${U64.to_str(gs.score)} lives=${U64.to_str(gs.lives)} streak=${U64.to_str(gs.streak)} correct=${U64.to_str(gs.correct)}/6${danger}"
}

question_text : GameState -> Str
question_text = |gs| {
    q = question_for(gs.round)
    c1 = displayed_choice(gs, q, 0)
    c2 = displayed_choice(gs, q, 1)
    c3 = displayed_choice(gs, q, 2)
    c4 = displayed_choice(gs, q, 3)
    round_disp = gs.round + 1
    "Q${U64.to_str(round_disp)}/6 ${q.prompt} | 1) ${c1} 2) ${c2} 3) ${c3} 4) ${c4} | answer <n> or bare 1-4, hint -25, challenge off quits"
}

is_win : GameState -> Bool
is_win = |gs| gs.correct >= 4 and gs.round >= 6

grade_text : GameState -> Str
grade_text = |gs|
    if gs.correct >= 6 {
        "S"
    } else if gs.correct == 5 {
        "A"
    } else if gs.correct == 4 and gs.score >= 500 {
        "B"
    } else if gs.correct == 4 {
        "C"
    } else {
        "-"
    }

final_text : GameState -> Str
final_text = |gs| {
    grade = grade_text(gs)
    next_run = gs.run + 1
    if is_win(gs) {
        "WIN grade=${grade} correct=${U64.to_str(gs.correct)}/6 score=${U64.to_str(gs.score)} lives=${U64.to_str(gs.lives)} | next banks score into harder run ${U64.to_str(next_run)}, challenge off exits"
    } else {
        "LOSE correct=${U64.to_str(gs.correct)}/6 (need 4) score=${U64.to_str(gs.score)} lives=${U64.to_str(gs.lives)} | next banks score into harder run ${U64.to_str(next_run)}, challenge off exits"
    }
}

start_challenge_run : Model, U64, U64, Str -> Model
start_challenge_run = |model, run, score, banner| {
    gs = { run: run, round: 0, score: score, lives: lives_for_run(run), streak: 0, correct: 0, hint_used: 0, over: 0 }
    hud = hud_text(gs)
    question = question_text(gs)
    { ..model, game: encode_game(gs), outcome: "challenge-start", stdio_reply: "${banner} | ${hud} | ${question}" }
}

exit_challenge : Model -> Model
exit_challenge = |model|
    if model.game == "" {
        { ..model, outcome: "challenge-off", stdio_reply: "CHALLENGE already off - type challenge to start" }
    } else {
        gs = parse_game(model.game)
        { ..model, game: "", outcome: "challenge-off", stdio_reply: "CHALLENGE OFF final_score=${U64.to_str(gs.score)} forfeited | back to chat channel=${model.active_channel} nick=${model.nick}" }
    }

answer_challenge : Model, U64 -> Model
answer_challenge = |model, n| {
    gs = parse_game(model.game)
    if gs.over == 1 {
        hud = hud_text(gs)
        final = final_text(gs)
        { ..model, outcome: "challenge-over", stdio_reply: "ERR: game_over | ${hud} | ${final}" }
    } else {
        q = question_for(gs.round)
        want = correct_display(gs, q)
        right_text = displayed_choice(gs, q, want - 1)
        points = (100 + gs.round * 25 + gs.streak * 10) * gs.run
        gs2 = if n == want {
            { ..gs, round: gs.round + 1, score: gs.score + points, streak: gs.streak + 1, correct: gs.correct + 1, hint_used: 0, over: if gs.round + 1 >= 6 { 1 } else { 0 } }
        } else {
            lives2 = if gs.lives == 0 { 0 } else { gs.lives - 1 }
            { ..gs, round: gs.round + 1, lives: lives2, streak: 0, hint_used: 0, over: if gs.round + 1 >= 6 or lives2 == 0 { 1 } else { 0 } }
        }
        prefix = if n == want {
            "CORRECT +${U64.to_str(points)} streak=${U64.to_str(gs2.streak)}"
        } else {
            "WRONG correct was ${U64.to_str(want)}) ${right_text} lives=${U64.to_str(gs2.lives)}"
        }
        outcome = if gs2.over == 1 {
            if is_win(gs2) { "challenge-win" } else { "challenge-lose" }
        } else if n == want {
            "challenge-correct"
        } else {
            "challenge-wrong"
        }
        hud = hud_text(gs2)
        tail = if gs2.over == 1 { final_text(gs2) } else { question_text(gs2) }
        { ..model, game: encode_game(gs2), outcome: outcome, stdio_reply: "${prefix} | ${hud} | ${tail}" }
    }
}

hint_challenge : Model -> Model
hint_challenge = |model| {
    gs = parse_game(model.game)
    if gs.over == 1 {
        hud = hud_text(gs)
        final = final_text(gs)
        { ..model, outcome: "challenge-over", stdio_reply: "ERR: game_over | ${hud} | ${final}" }
    } else if gs.hint_used == 1 {
        hud = hud_text(gs)
        question = question_text(gs)
        { ..model, outcome: "challenge-hint", stdio_reply: "ERR: hint already used this round | ${hud} | ${question}" }
    } else {
        q = question_for(gs.round)
        score2 = if gs.score >= 25 { gs.score - 25 } else { 0 }
        gs2 = { ..gs, score: score2, hint_used: 1 }
        hud = hud_text(gs2)
        question = question_text(gs2)
        { ..model, game: encode_game(gs2), outcome: "challenge-hint", stdio_reply: "HINT -25 score=${U64.to_str(score2)} | ${q.hint} | ${hud} | ${question}" }
    }
}

apply_challenge_cmd : Model, Str, Str -> Model
apply_challenge_cmd = |model, command, raw| {
    arg = first_word_of(RocText.split_first_word(raw).rest)
    if command == "challenge" {
        if arg == "off" or arg == "quit" {
            exit_challenge(model)
        } else if model.game == "" {
            start_challenge_run(model, 1, 0, "CHALLENGE IRC protocol - 6 rounds, 3 lives, win 4/6")
        } else {
            gs = parse_game(model.game)
            hud = hud_text(gs)
            tail = if gs.over == 1 { final_text(gs) } else { question_text(gs) }
            { ..model, outcome: "challenge-status", stdio_reply: "CHALLENGE already running | ${hud} | ${tail}" }
        }
    } else if command == "quit" {
        exit_challenge(model)
    } else if model.game == "" {
        { ..model, outcome: "challenge-off", stdio_reply: "ERR: no_challenge - type challenge to start" }
    } else if command == "help" {
        gs = parse_game(model.game)
        hud = hud_text(gs)
        tail = if gs.over == 1 { final_text(gs) } else { question_text(gs) }
        { ..model, outcome: "challenge-help", stdio_reply: "CHALLENGE COMMANDS: challenge, answer <1-4> or bare 1-4, hint (-25 once/round), next (after game over), challenge off/quit | ${hud} | ${tail}" }
    } else if command == "hint" {
        hint_challenge(model)
    } else if command == "next" {
        gs = parse_game(model.game)
        if gs.over == 1 {
            start_challenge_run(model, gs.run + 1, gs.score, "BANKED score=${U64.to_str(gs.score)} into harder run ${U64.to_str(gs.run + 1)} (fewer lives, rotated choices, scaled points)")
        } else {
            hud = hud_text(gs)
            question = question_text(gs)
            { ..model, outcome: "challenge-status", stdio_reply: "ERR: finish this run first | ${hud} | ${question}" }
        }
    } else {
        n_str = if command == "answer" { arg } else { command }
        n = match U64.from_str(n_str) {
            Ok(v) => v
            Err(_) => 0
        }
        if n < 1 or n > 4 {
            gs = parse_game(model.game)
            hud = hud_text(gs)
            question = question_text(gs)
            { ..model, outcome: "challenge-error", stdio_reply: "ERR: usage answer <1-4> | ${hud} | ${question}" }
        } else {
            answer_challenge(model, n)
        }
    }
}

# --- Domain helpers --------------------------------------------------------

ensure_channel : Model, Str, Str -> Model
ensure_channel = |model, name, member| {
    if List.any(model.channels, |c| c.name == name) {
        add_member(model, name, member)
    } else {
        new_ch = { name: name, topic: "", unread: 0, members: if member == "" { [] } else { [member] } }
        { ..model, channels: List.append(model.channels, new_ch) }
    }
}

add_member : Model, Str, Str -> Model
add_member = |model, chan_name, member| {
    if member == "" {
        model
    } else {
        chans = List.map(model.channels, |c| {
            if c.name == chan_name and !List.any(c.members, |m| m == member) {
                { ..c, members: List.append(c.members, member) }
            } else {
                c
            }
        })
        { ..model, channels: chans }
    }
}

clear_unread : Model, Str -> Model
clear_unread = |model, chan_name| {
    chans = List.map(model.channels, |c| if c.name == chan_name { { ..c, unread: 0 } } else { c })
    { ..model, channels: chans }
}

known_message : Model, Str -> Bool
known_message = |model, id| id != "" and List.any(model.messages, |m| m.id == id)

append_msg : Model, Str, Str, Str, Str, Str, Str -> Model
append_msg = |model, chan, author, text, kind, verb, target| {
    msg_id = "msg-${U64.to_str(List.len(model.messages) + 1)}"
    entry = {
        id: msg_id,
        channel: chan,
        author: author,
        text: text,
        kind: kind,
        link_verb: verb,
        link_target: target,
    }
    chans = List.map(model.channels, |c| {
        if c.name == chan and chan != model.active_channel {
            { ..c, unread: c.unread + 1 }
        } else {
            c
        }
    })
    { ..model, channels: chans, messages: List.append(model.messages, entry) }
}

# --- Composable id-layout & Semantic UI view -------------------------------

irc_layout_tree = Layout.preset_side_panel

view : Model -> Str
view = |model| layout(model, 1024, 720)

layout : Model, U64, U64 -> Str
layout = |model, width, _height| {
    w_u32 = clamp_u32(width, 80)
    bp = Layout.breakpoint_px(w_u32)
    bp_str = match bp {
        SM => "sm"
        MD => "md"
        LG => "lg"
        XL => "xl"
    }
    slots = Layout.collect_slots(irc_layout_tree)

    chan_items = List.map(model.channels, |c| {
        mark = if c.name == model.active_channel { "* " } else { "  " }
        badge = if c.unread > 0 { " [${U64.to_str(c.unread)}]" } else { "" }
        Ui.item_text("${mark}${c.name}${badge}")
    })
    sidebar_node = Ui.sidebar("Channels", [
        Ui.heading(2, "Rooms (${U64.to_str(List.len(model.channels))})"),
        Ui.list("unordered", chan_items),
    ])

    active_topic = match List.find_first(model.channels, |c| c.name == model.active_channel) {
        Ok(c) => c.topic
        Err(_) => ""
    }
    chan_msgs = List.keep_if(model.messages, |m| m.channel == model.active_channel)
    msg_items = if List.is_empty(chan_msgs) {
        [Ui.item_text("(no messages yet)")]
    } else {
        List.map(chan_msgs, |m| {
            prefix = if m.kind == "action" { "* ${m.author}" } else { "<${m.author}>" }
            link_tag = if m.link_verb == "" { "" } else { " [${m.link_verb}:${m.link_target}]" }
            Ui.item_text("${prefix} ${m.text}${link_tag}")
        })
    }
    chat_panel = Ui.panel("Room ${model.active_channel}", [
        Ui.note("Topic: ${active_topic}"),
        Ui.list("unordered", msg_items),
        Ui.form("send_chat", [
            Ui.field("text", "Message", "text", ""),
            Ui.button("send", "Send"),
        ]),
    ])

    challenge_buttons = [
        Ui.button("challenge", "Challenge"),
        Ui.button("answer_1", "Answer 1"),
        Ui.button("answer_2", "Answer 2"),
        Ui.button("answer_3", "Answer 3"),
        Ui.button("answer_4", "Answer 4"),
        Ui.button("hint", "Hint"),
        Ui.button("next", "Next"),
        Ui.button("help", "Help"),
    ]
    challenge_panel = if model.game == "" {
        Ui.panel("Challenge", [
            Ui.note("HUD challenge off - [Challenge] 6 IRC protocol rounds, 3 lives, win 4/6; type challenge to start"),
            Ui.form("challenge_controls", challenge_buttons),
        ])
    } else {
        gs = parse_game(model.game)
        challenge_body = if gs.over == 1 { final_text(gs) } else { question_text(gs) }
        Ui.panel("Challenge", [
            Ui.note(hud_text(gs)),
            Ui.note(challenge_body),
            Ui.form("challenge_controls", challenge_buttons),
        ])
    }

    body = match bp {
        SM => Ui.section("Chat", [chat_panel, sidebar_node])
        _ => Ui.split("h", [25, 75], [sidebar_node, chat_panel])
    }
    status = Ui.status_bar_text(
        "Chat",
        "nick=${model.nick} channel=${model.active_channel} msgs=${U64.to_str(List.len(model.messages))} panes=${U64.to_str(List.len(slots))} bp=${bp_str}",
    )
    doc = Ui.doc(
        "Chat",
        Ui.document([Ui.page("Chat", [body, challenge_panel, status])]),
        [
            Ui.action("send", "send_chat", "Send"),
            Ui.action("list", "list_channels", "Channels"),
            Ui.action("challenge", "challenge", "Challenge"),
            Ui.action("answer_1", "answer 1", "Answer 1"),
            Ui.action("answer_2", "answer 2", "Answer 2"),
            Ui.action("answer_3", "answer 3", "Answer 3"),
            Ui.action("answer_4", "answer 4", "Answer 4"),
            Ui.action("hint", "hint", "Hint"),
            Ui.action("next", "next", "Next"),
            Ui.action("help", "help", "Help"),
        ],
    )
    Ui.render_json(doc)
}

# --- Records, Wants, Snapshot / Restore ------------------------------------

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |model|
    if model.local_only {
        "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
    } else {
        "{\"v\":1,\"subscribe\":[\"players\",\"chat.history\"],\"requests\":[]}"
    }

records : Model -> Str
records = |model| {
    ch_j = Str.join_with(List.map(model.channels, encode_channel), ",")
    msg_j = Str.join_with(List.map(model.messages, encode_msg), ",")
    trefs_j = Str.join_with(List.map(irc_transclude_refs(model), Line.json_quote), ",")
    "{\"app_id\":\"irc\",\"events\":${U64.to_str(model.events)},\"last_participant\":${U64.to_str(model.last_participant)},\"last_payload\":${Line.json_quote(model.last_payload)},\"nick\":${Line.json_quote(model.nick)},\"active_channel\":${Line.json_quote(model.active_channel)},\"outcome\":${Line.json_quote(model.outcome)},\"game\":${Line.json_quote(model.game)},\"channels\":[${ch_j}],\"messages\":[${msg_j}],\"transclude_refs\":[${trefs_j}]}"
}

encode_channel : Channel -> Str
encode_channel = |c| {
    mems = Str.join_with(List.map(c.members, Line.json_quote), ",")
    "{\"name\":${Line.json_quote(c.name)},\"uri\":${Line.json_quote(channel_uri(c.name))},\"topic\":${Line.json_quote(c.topic)},\"unread\":${U64.to_str(c.unread)},\"members\":[${mems}]}"
}

encode_msg : ChatMsg -> Str
encode_msg = |m| {
    "{\"id\":${Line.json_quote(m.id)},\"channel\":${Line.json_quote(m.channel)},\"author\":${Line.json_quote(m.author)},\"text\":${Line.json_quote(m.text)},\"kind\":${Line.json_quote(m.kind)},\"link_verb\":${Line.json_quote(m.link_verb)},\"link_target\":${Line.json_quote(m.link_target)}}"
}

snapshot : Model -> Str
snapshot = |model| {
    mode_field = if model.local_only { ",\"local_only\":true" } else { "" }
    ch_j = Str.join_with(List.map(model.channels, encode_channel), ",")
    msg_j = Str.join_with(List.map(model.messages, encode_msg), ",")
    "{\"v\":\"IRC1\"${mode_field},\"events\":${U64.to_str(model.events)},\"lp\":${U64.to_str(model.last_participant)},\"pl\":${Line.json_quote(model.last_payload)},\"nick\":${Line.json_quote(model.nick)},\"active\":${Line.json_quote(model.active_channel)},\"outcome\":${Line.json_quote(model.outcome)},\"game\":${Line.json_quote(model.game)},\"channels\":[${ch_j}],\"messages\":[${msg_j}]}"
}

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) =>
        if RocJson.get_string_or(doc, "v", "") != "IRC1" {
            init(0)
        } else {
            chans = List.map(RocJson.get_array_or(doc, "channels", []), |item| {
                name: RocJson.get_string_or(item, "name", ""),
                topic: RocJson.get_string_or(item, "topic", ""),
                unread: RocJson.get_number_u64_or(item, "unread", 0),
                members: List.map(RocJson.get_array_or(item, "members", []), as_str_or_empty),
            })
            msgs = List.map(RocJson.get_array_or(doc, "messages", []), |item| {
                id: RocJson.get_string_or(item, "id", ""),
                channel: RocJson.get_string_or(item, "channel", ""),
                author: RocJson.get_string_or(item, "author", ""),
                text: RocJson.get_string_or(item, "text", ""),
                kind: RocJson.get_string_or(item, "kind", ""),
                link_verb: RocJson.get_string_or(item, "link_verb", ""),
                link_target: RocJson.get_string_or(item, "link_target", ""),
            })
            # Legacy snapshots have no game field: restore game="" (off).
            # A malformed game value is dropped rather than resurrected.
            game_raw = RocJson.get_string_or(doc, "game", "")
            {
                channels: if List.is_empty(chans) { init(0).channels } else { chans },
                active_channel: RocJson.get_string_or(doc, "active", ""),
                nick: RocJson.get_string_or(doc, "nick", ""),
                messages: msgs,
                local_only: RocJson.get_bool_or(doc, "local_only", Bool.False),
                refused_caps: [],
                events: RocJson.get_number_u64_or(doc, "events", 0),
                last_participant: RocJson.get_number_u64_or(doc, "lp", 0),
                last_payload: RocJson.get_string_or(doc, "pl", ""),
                outcome: RocJson.get_string_or(doc, "outcome", ""),
                stdio_reply: "READY Chat",
                game: if game_raw == "" or valid_game(game_raw) { game_raw } else { "" },
            }
        }
}

# --- Shared helpers --------------------------------------------------------

as_str_or_empty : RocJson -> Str
as_str_or_empty = |val| match RocJson.as_string(val) {
    Ok(s) => s
    Err(_) => ""
}

first_word_of : Str -> Str
first_word_of = |s| RocText.split_first_word(s).first

clamp_u32 : U64, U32 -> U32
clamp_u32 = |n, fallback|
    if n == 0 { fallback } else if n > 65535 { 65535.U32 } else { n.to_u32_wrap() }

# --- Expect tests ----------------------------------------------------------

expect {
    m0 = init(1)
    m1 = update(m0, 1, "/say hello-wasm")
    m1.events == 1 and List.len(m1.messages) == 1
}

expect {
    m0 = stdio_init(0)
    m1 = stdio_update(m0, "/join #general")
    m2 = stdio_update(m1, "/say Café 東京 🚀 alpha-seg2 beta-seg3 gamma-seg4 delta-seg5")
    m3 = stdio_update(m2, "/hist 4")
    stdio_view(m1) == "JOINED #general"
    and Str.contains(stdio_view(m2), "東京")
    and Str.contains(stdio_view(m2), "delta-seg5")
    and stdio_view(m3) == "HIST count=1"
}

expect {
    m0 = init(0)
    m1 = update(m0, 1, "/msg #general ping")
    unread_gen = match List.find_first(m1.channels, |c| c.name == "#general") {
        Ok(c) => c.unread
        Err(_) => 99
    }
    m2 = update(m1, 1, "/join #general")
    unread_after = match List.find_first(m2.channels, |c| c.name == "#general") {
        Ok(c) => c.unread
        Err(_) => 99
    }
    unread_gen == 1 and unread_after == 0
}

expect {
    m0 = init(0)
    m1 = update(m0, 1, "{\"text\":\"bad\",\"link\":{\"verb\":\"supersede\",\"target\":\"msg-1\"}}")
    m1.outcome == "refused-supersede" and List.is_empty(m1.messages)
}

expect {
    m0 = update(init(0), 1, "/nick alice")
    m1 = update(m0, 1, "/me waves")
    restored = restore(snapshot(m1))
    restored.nick == "alice" and List.len(restored.messages) == 1 and restore("bad").events == 0
}

expect {
    start = stdio_init(0)
    posted = stdio_update(start, "/say original")
    missing_line = stdio_update(posted, "/reply msg-99 dangling")
    missing_world = update(posted, 1, "{\"channel\":\"#imaginary\",\"text\":\"dangling\",\"link\":{\"verb\":\"reply\",\"target\":\"msg-99\"}}")
    replied = stdio_update(missing_line, "/reply msg-1 line response")
    resumed = restore(snapshot(replied))
    world_replied = update(resumed, 1, "{\"channel\":\"#general\",\"text\":\"world response\",\"link\":{\"verb\":\"reply\",\"target\":\"msg-1\"}}")
    line_link_ok = match List.last(resumed.messages) {
        Ok(msg) => msg.text == "line response" and msg.link_verb == "reply" and msg.link_target == "msg-1"
        Err(_) => Bool.False
    }
    world_link_ok = match List.last(world_replied.messages) {
        Ok(msg) =>
            msg.channel == "#general" and msg.text == "world response"
            and msg.link_verb == "reply" and msg.link_target == "msg-1"
        Err(_) => Bool.False
    }
    stdio_view(missing_line) == "ERR: reply_target_not_found"
    and missing_line.messages == posted.messages
    and missing_world.outcome == "reply-target-missing"
    and missing_world.messages == posted.messages and missing_world.channels == posted.channels
    and stdio_view(replied) == "REPLY #lobby ->msg-1 line response"
    and resumed.messages == replied.messages
    and List.len(world_replied.messages) == 3
    and line_link_ok and world_link_ok
}

expect {
    # Win path: all six correct (mix of answer <n> and bare digits),
    # then next banks the score into a harder, choice-rotated run 2.
    m0 = stdio_init(0)
    m1 = stdio_update(m0, "challenge")
    m2 = stdio_update(m1, "answer 2")
    m3 = stdio_update(m2, "1")
    m4 = stdio_update(m3, "answer 3")
    m5 = stdio_update(m4, "4")
    m6 = stdio_update(m5, "answer 2")
    m7 = stdio_update(m6, "3")
    m8 = stdio_update(m7, "next")
    m9 = stdio_update(m8, "answer 1")
    Str.contains(stdio_view(m1), "CHALLENGE IRC protocol")
    and Str.contains(view(m0), "HUD challenge off")
    and Str.contains(view(m1), "HUD run=1")
    and Str.contains(view(m1), "Answer 1")
    and m7.outcome == "challenge-win"
    and Str.contains(stdio_view(m7), "WIN grade=S correct=6/6 score=1125")
    and m7.game == "1|6|1125|3|6|6|0|1"
    and Str.contains(stdio_view(m8), "BANKED score=1125 into harder run 2")
    and m8.game == "2|0|1125|2|0|0|0|0"
    and m9.outcome == "challenge-correct"
    and m9.game == "2|1|1325|2|1|1|0|0"
}

expect {
    # Lose path: three wrong answers spend all lives and end the run
    # early; the second wrong leaves one life and raises DANGER.
    m1 = stdio_update(stdio_init(0), "challenge")
    m2 = stdio_update(m1, "1")
    m3 = stdio_update(m2, "answer 2")
    m4 = stdio_update(m3, "1")
    m2.outcome == "challenge-wrong"
    and Str.contains(stdio_view(m3), "DANGER last life!")
    and m4.outcome == "challenge-lose"
    and Str.contains(stdio_view(m4), "LOSE correct=0/6 (need 4)")
    and m4.game == "1|3|0|0|0|0|0|1"
}

expect {
    # Hint costs 25 once per round (floored at 0); a repeat hint in the
    # same round is refused without charge.
    m1 = stdio_update(stdio_init(0), "challenge")
    m2 = stdio_update(m1, "hint")
    m3 = stdio_update(m2, "answer 2")
    m4 = stdio_update(m3, "hint")
    m5 = stdio_update(m4, "hint")
    m2.game == "1|0|0|3|0|0|1|0"
    and Str.contains(stdio_view(m2), "HINT -25 score=0")
    and Str.contains(stdio_view(m4), "HINT -25 score=75")
    and Str.contains(stdio_view(m5), "hint already used this round")
    and m5.game == "1|1|75|3|1|1|1|0"
}

expect {
    # Snapshot/records carry the game field and restore resumes mid-run.
    m1 = stdio_update(stdio_init(0), "challenge")
    m2 = stdio_update(m1, "answer 2")
    restored = restore(snapshot(m2))
    resumed = stdio_update(restored, "answer 1")
    m2.game == "1|1|100|3|1|1|0|0"
    and Str.contains(snapshot(m2), "\"game\":\"1|1|100|3|1|1|0|0\"")
    and Str.contains(records(m2), "\"game\":\"1|1|100|3|1|1|0|0\"")
    and restored.game == m2.game
    and resumed.outcome == "challenge-correct"
}

expect {
    # Legacy snapshot without a game field restores game="" (off) with
    # the rest of the state intact, and a fresh challenge can start.
    legacy = "{\"v\":\"IRC1\",\"events\":2,\"lp\":1,\"pl\":\"/nick alice\",\"nick\":\"alice\",\"active\":\"#lobby\",\"outcome\":\"nick\",\"channels\":[{\"name\":\"#lobby\",\"topic\":\"Welcome to Chat\",\"unread\":0,\"members\":[\"alice\"]}],\"messages\":[]}"
    restored = restore(legacy)
    started = stdio_update(restored, "challenge")
    restored.game == ""
    and restored.nick == "alice"
    and restored.active_channel == "#lobby"
    and started.game == "1|0|0|3|0|0|0|0"
}

expect {
    # Game off: bare digits and quit keep their existing behaviour.
    # Game on: help is challenge help and quit/challenge off exit to
    # chat, after which ordinary chat commands work again.
    idle = stdio_init(0)
    bare_off = stdio_update(idle, "1")
    quit_off = stdio_update(idle, "quit")
    m1 = stdio_update(idle, "challenge")
    helped = stdio_update(m1, "help")
    quit_on = stdio_update(helped, "quit")
    chatted = stdio_update(quit_on, "/say back again")
    m2 = stdio_update(chatted, "challenge")
    off = stdio_update(m2, "challenge off")
    answer_off = stdio_update(off, "answer 1")
    bare_off.outcome == "unknown"
    and stdio_view(quit_off) == "BYE"
    and Str.contains(stdio_view(helped), "CHALLENGE COMMANDS")
    and quit_on.game == "" and quit_on.outcome == "challenge-off"
    and List.len(chatted.messages) == 1
    and off.game == "" and off.outcome == "challenge-off"
    and Str.contains(stdio_view(answer_off), "ERR: no_challenge")
}

expect {
    started = update(init(1), 1, "challenge")
    answered = update(started, 1, "2")
    answered.game == "1|1|100|3|1|1|0|0"
}

# The reserved launch uses the normal seed-zero rules without live inputs.
expect {
    live_start = init(0)
    local_start = init(18446744073709551615)
    join_event = "{\"cap\":\"players\",\"event\":\"joined\",\"participant\":{\"id\":7,\"name\":\"Ann\"}}"
    played = update(local_start, 1, "/say hello")
    saved = snapshot(played)
    loaded = restore(saved)
    local_start == { ..live_start, local_only: Bool.True }
    and wants(live_start) == "{\"v\":1,\"subscribe\":[\"players\",\"chat.history\"],\"requests\":[]}"
    and wants(restore(snapshot(live_start))) == wants(live_start)
    and !(Str.contains(snapshot(live_start), "local_only"))
    and wants(local_start) == "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
    and update(local_start, 0, join_event) == local_start
    and wants(played) == wants(local_start)
    and wants(loaded) == wants(local_start)
    and snapshot(loaded) == saved
    and records(loaded) == records(played)
    and List.len(loaded.messages) == 1
}

# --- Shared SocialApi, Primitives & Transclude integration ------------------

channel_uri : Str -> Str
channel_uri = |name| SocialApi.ref_uri(SocialApi.Surface.Irc, "channel", name)

extract_chat_refs : Str -> List(Str)
extract_chat_refs = |text| Primitives.extract_refs(text)

irc_transclude_refs : Model -> List(Str)
irc_transclude_refs = |model|
    List.fold(model.messages, [], |acc, msg| {
        match Transclude.parse_directives(msg.text) {
            Ok(dirs) => List.concat(acc, List.map(dirs, |d| d.target))
            Err(_) => acc
        }
    })

expect {
    u = channel_uri("general")
    m1 = stdio_update(stdio_update(stdio_init(0), "join #general"), "say see @ref(target=\"${u}\")")
    rec = records(m1)
    u == "id.irc/v1:channel:general"
        and extract_chat_refs("See [[note:rules]]") == ["note:rules"]
        and Str.contains(rec, "\"uri\":\"id.irc/v1:channel:")
        and Str.contains(rec, "\"transclude_refs\":[\"${u}\"]")
        and stdio_update(stdio_init(0), "reset").outcome == "reset"
        and stdio_update(stdio_init(0), "clear").outcome == "reset"
}

# Oracle (R4.10): OptionalCap runtime refusal suppresses refused subscription in wants without crashing.
expect {
    m0 = init(1)
    m1 = update(m0, 0, "{\"cap\":\"subscription\",\"spec\":\"players\",\"ok\":false,\"error\":\"cap_denied\"}")
    m2 = update(m1, 0, "{\"cap\":\"subscription\",\"spec\":\"chat.history\",\"ok\":false,\"error\":\"cap_denied\"}")
    Str.contains(wants(m0), "\"players\"")
        and !Str.contains(wants(m1), "\"players\"")
        and Str.contains(wants(m1), "\"chat.history\"")
        and wants(m2) == "{}"
        and view(m2) != ""
}
