import lib.Ui
import lib.Line
import lib.RocJson
import layout.Layout
import lib.RocText
import primitives.Primitives
import qotd_api.QotdApi

## Default `id` Layout View (`id_default_home`).
##
## Coordinates the 5 default workspace regions:
## 1. `[1:Explore+Graph]` (`explore_graph`) — Explorer + D5 polar radial graph
## 2. `[2:Stream]` (`stream`) — Global All-`id` interactive stream
## 3. `[3:Discover]` (`discover`) — Merged Recent + Recommendations + Live Activity
## 4. `[4:Apps/BG]` (`apps`) — Open app tabs, background sessions, contained embed pane
## 5. `[5:QOTD]` (`qotd`) — Daily quote banner
##
## Strictly Pure: zero capabilities (`permissions = ["layout.self"]`), zero `RocCap`,
## zero `plaza_wants`, zero ANSI ESC bytes in semantic and stdio views.

SessionEntry : {
    session_id : Str,
    slot_id : Str,
    app_id : Str,
    counter : U64,
    restarts : U64,
    status : Str,
}

Challenge : {
    active : Bool,
    status : Str,
    round : U64,
    score : U64,
    banked : U64,
    goal : U64,
    lives : U64,
    strikes : U64,
    streak : U64,
    q_idx : U64,
    hint_shown : Bool,
    hint_text : Str,
    hints_used : U64,
}

ChallengeQuestion : {
    prompt : Str,
    answer : Str,
    hint : Str,
}

Model : {
    active_page : U64,
    breakpoint : Str,
    drawer_open : Bool,
    restarts : U64,
    sessions : List(SessionEntry),
    next_session_num : U64,
    qotd : Str,
    stream_entries : List(Str),
    steps : U64,
    last_msg : Str,
    challenge : Challenge,
}

App := {}.{
    State : Model

    ## Pure `roc-world` program (`platform-pure.roc` — NO `wants`).
    program_pure : {
        init : U64 -> Model,
        update : Model, U64, Str -> Model,
        view : Model -> Str,
        layout : Model, U64, U64 -> Str,
        records : Model -> Str,
        snapshot : Model -> Str,
        restore : Str -> Model,
    }
    program_pure = { init, update, view, layout, records, snapshot, restore }

    ## `roc-web-wasm` program (pure empty `wants = "{}"`).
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

    ## `roc-stdio` line-oriented program (strictly zero `0x1B` ESC bytes).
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

default_home_tree = |preset_name| match Layout.preset(preset_name) {
    Ok(node) => node
    Err(_) => Layout.preset_id_default_home
}

init : U64 -> Model
init = |seed| {
    preset_name = if seed == 18446744073709551615 { "single" } else { "id_default_home" }
    _root = default_home_tree(preset_name)
    {
        active_page: 0,
        breakpoint: "xl",
        drawer_open: Bool.False,
        restarts: 0,
        sessions: [
            {
                session_id: "sess-initial-1",
                slot_id: "slot-1",
                app_id: "docs-viewer",
                counter: 1,
                restarts: 0,
                status: "foreground",
            },
        ],
        next_session_num: 2,
        qotd: {
            q = QotdApi.quote_for_date(default_qotd_date)
            "${q.text} — ${q.author}"
        },
        stream_entries: [
            "[chat] alice: Welcome to the unified ID stream!",
            "[${Primitives.canonical_app_id("phpbb")}] bob: Thread: Architecture notes for default view.",
            "[${Primitives.canonical_app_id("twitter")}] carol: Deterministic polar radial graphs shipped!",
            "[app_result] dave: chess match 1-0",
        ],
        steps: 0,
        last_msg: "READY preset=id_default_home bp=xl restarts=0",
        challenge: idle_challenge(0, wrap_q(if seed > 99 { 99 } else { seed })),
    }
}

wants : Model -> Str
wants = |_model| "{}"

page_name : U64 -> Str
page_name = |idx| {
    if idx == 0 {
        "explore_graph"
    } else if idx == 1 {
        "stream"
    } else if idx == 2 {
        "discover"
    } else if idx == 3 {
        "apps"
    } else if idx == 4 {
        "qotd"
    } else {
        "explore_graph"
    }
}

page_label : U64 -> Str
page_label = |idx| {
    if idx == 0 {
        "[1:Explore+Graph]"
    } else if idx == 1 {
        "[2:Stream]"
    } else if idx == 2 {
        "[3:Discover]"
    } else if idx == 3 {
        "[4:Apps/BG]"
    } else if idx == 4 {
        "[5:QOTD]"
    } else {
        "[1:Explore+Graph]"
    }
}

parse_page_token : Str -> Try(U64, [UnknownPage])
parse_page_token = |tok| {
    low = lowercase_ascii(tok)
    if low == "1" or low == "explore_graph" or low == "explore" or low == "center" {
        Ok(0)
    } else if low == "2" or low == "stream" {
        Ok(1)
    } else if low == "3" or low == "discover" {
        Ok(2)
    } else if low == "4" or low == "apps" or low == "bg" {
        Ok(3)
    } else if low == "5" or low == "qotd" {
        Ok(4)
    } else {
        Err(UnknownPage)
    }
}

switch_page : Model, U64 -> Model
switch_page = |model, target| {
    clamped = if target > 4 { 0 } else { target }
    name = page_name(clamped)
    {
        active_page: clamped,
        breakpoint: model.breakpoint,
        drawer_open: model.drawer_open,
        restarts: model.restarts,
        sessions: model.sessions,
        next_session_num: model.next_session_num,
        qotd: model.qotd,
        stream_entries: model.stream_entries,
        challenge: model.challenge,
        steps: model.steps + 1,
        last_msg: "PAGE: ${name} restarts=${U64.to_str(model.restarts)}",
    }
}

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    # Verbatim button labels work typed: "[Challenge]", "[Answer discover]",
    # "+ Launch App" and the page tabs canonicalise to plain commands.
    original = Line.format_line(raw_ev)
    lowered = lowercase_ascii(original)
    # Only button-shaped input is canonicalised; free text (post ...) keeps case.
    unbuttoned = if !(starts_with_bracket(lowered)) and lowered != "+ launch app" {
        original
    } else if lowered == "[1:explore+graph]" {
        "1"
    } else if lowered == "[2:stream]" {
        "2"
    } else if lowered == "[3:discover]" {
        "3"
    } else if lowered == "[4:apps/bg]" {
        "4"
    } else if lowered == "[5:qotd]" {
        "5"
    } else {
        strip_button_chars(lowered)
    }
    formatted = Line.format_line(unbuttoned)
    clean = if formatted == "launch app" { "launch decks" } else { formatted }
    if clean == "" {
        model
    } else {
        match parse_page_token(clean) {
            Ok(idx) => switch_page(model, idx)
            Err(_) => dispatch_command(model, clean)
        }
    }
}

dispatch_command : Model, Str -> Model
dispatch_command = |model, clean| {
    cmd = Line.parse_line(clean)
    low_cmd = lowercase_ascii(cmd.command)
    match low_cmd {
        "page" => {
            match Line.arg(cmd, 0) {
                Err(_) => notice(model, "PAGE usage: page <1-5|explore|stream|discover|apps|qotd>; page unchanged (${page_name(model.active_page)}).")
                Ok(tok) => match parse_page_token(tok) {
                    Ok(idx) => switch_page(model, idx)
                    Err(_) => notice(model, "PAGE unknown '${Line.sanitize(tok)}'; page unchanged (${page_name(model.active_page)}). Try page 1..5.")
                }
            }
        }
        "bp" => match Line.arg(cmd, 0) {
            Ok(tok) => apply_breakpoint(model, tok)
            Err(_) => notice(model, "BP usage: bp xl|lg|md|sm; breakpoint unchanged (${model.breakpoint}).")
        }
        "breakpoint" => match Line.arg(cmd, 0) {
            Ok(tok) => apply_breakpoint(model, tok)
            Err(_) => notice(model, "BP usage: bp xl|lg|md|sm; breakpoint unchanged (${model.breakpoint}).")
        }
        "resize" => {
            arg0 = Line.arg(cmd, 0) ?? ""
            if !(is_digits(arg0)) {
                notice(model, "RESIZE usage: resize <width>; breakpoint unchanged (${model.breakpoint}).")
            } else {
            w = parse_u32_or(arg0, 1440.U32)
            bp = if w >= 200.U32 {
                Layout.breakpoint_px(w)
            } else {
                Layout.breakpoint_cols(w)
            }
            apply_breakpoint(model, bp_to_str(bp))
            }
        }
        "drawer" => {
            next_open = if model.drawer_open { Bool.False } else { Bool.True }
            state_str = if next_open { "open" } else { "closed" }
            {
                active_page: model.active_page,
                breakpoint: model.breakpoint,
                drawer_open: next_open,
                restarts: model.restarts,
                sessions: model.sessions,
                next_session_num: model.next_session_num,
                qotd: model.qotd,
                stream_entries: model.stream_entries,
                challenge: model.challenge,
                steps: model.steps + 1,
                last_msg: "DRAWER ${state_str} restarts=${U64.to_str(model.restarts)}",
            }
        }
        "launch" => {
            app_id = lowercase_ascii(Line.sanitize(Line.arg(cmd, 0) ?? "decks"))
            n = model.next_session_num
            n_str = U64.to_str(n)
            new_sess : SessionEntry
            new_sess = {
                session_id: "sess-live-${n_str}",
                slot_id: "slot-${n_str}",
                app_id: app_id,
                counter: 1,
                restarts: 0,
                status: "background",
            }
            {
                active_page: model.active_page,
                breakpoint: model.breakpoint,
                drawer_open: model.drawer_open,
                restarts: model.restarts,
                sessions: List.append(model.sessions, new_sess),
                next_session_num: n + 1,
                qotd: model.qotd,
                stream_entries: model.stream_entries,
                challenge: model.challenge,
                steps: model.steps + 1,
                last_msg: "LAUNCHED ${app_id} sess-live-${n_str} restarts=${U64.to_str(model.restarts)}",
            }
        }
        "tick" => {
            ticked = List.map(model.sessions, |s| {
                session_id: s.session_id,
                slot_id: s.slot_id,
                app_id: s.app_id,
                counter: s.counter + 1,
                restarts: s.restarts,
                status: s.status,
            })
            {
                active_page: model.active_page,
                breakpoint: model.breakpoint,
                drawer_open: model.drawer_open,
                restarts: model.restarts,
                sessions: ticked,
                next_session_num: model.next_session_num,
                qotd: model.qotd,
                stream_entries: model.stream_entries,
                challenge: model.challenge,
                steps: model.steps + 1,
                last_msg: "TICKED sessions=${U64.to_str(List.len(ticked))} restarts=${U64.to_str(model.restarts)}",
            }
        }
        "post" => {
            body = join_args(cmd)
            if body == "" {
                notice(model, "POST usage: post <text>; nothing posted.")
            } else {
            next_entries = List.append(model.stream_entries, "[chat] user: ${Line.sanitize(body)}")
            {
                active_page: model.active_page,
                breakpoint: model.breakpoint,
                drawer_open: model.drawer_open,
                restarts: model.restarts,
                sessions: model.sessions,
                next_session_num: model.next_session_num,
                qotd: model.qotd,
                stream_entries: next_entries,
                challenge: model.challenge,
                steps: model.steps + 1,
                last_msg: "POSTED stream_count=${U64.to_str(List.len(next_entries))} restarts=${U64.to_str(model.restarts)}",
            }
            }
        }
        "step" => {
            next_steps = model.steps + 1
            {
                active_page: model.active_page,
                breakpoint: model.breakpoint,
                drawer_open: model.drawer_open,
                restarts: model.restarts,
                sessions: model.sessions,
                next_session_num: model.next_session_num,
                qotd: model.qotd,
                stream_entries: model.stream_entries,
                challenge: model.challenge,
                steps: next_steps,
                last_msg: "STEP ${U64.to_str(next_steps)} restarts=${U64.to_str(model.restarts)}",
            }
        }
        "challenge" => start_challenge(model)
        "play" => start_challenge(model)
        "restart" => restart_challenge(model)
        "help" => notice(model, "HELP ${goal_line(model.challenge)} ${buttons_line(model.challenge)} Commands: 1-5 page bp resize drawer launch tick post step challenge answer hint next restart quit.")
        "status" => notice(model, "STATUS PAGE: ${page_name(model.active_page)} bp=${model.breakpoint} ${challenge_status_line(model.challenge)} ${buttons_line(model.challenge)}")
        "answer" => {
            extra = Line.arg(cmd, 1) ?? ""
            if extra != "" {
                notice(model, "CHALLENGE usage: answer <one region-or-setting>; extra '${Line.sanitize(extra)}' rejected, no strike.")
            } else {
                answer_challenge(model, Line.arg(cmd, 0) ?? "")
            }
        }
        "hint" => hint_challenge(model)
        "next" => next_challenge(model)
        "quit" => {
            if model.challenge.active {
                quit_challenge(model)
            } else {
            {
                active_page: model.active_page,
                breakpoint: model.breakpoint,
                drawer_open: model.drawer_open,
                restarts: model.restarts,
                sessions: model.sessions,
                next_session_num: model.next_session_num,
                qotd: model.qotd,
                stream_entries: model.stream_entries,
                challenge: model.challenge,
                steps: model.steps + 1,
                last_msg: "BYE restarts=${U64.to_str(model.restarts)}",
            }
            }
        }
        _ => {
            {
                active_page: model.active_page,
                breakpoint: model.breakpoint,
                drawer_open: model.drawer_open,
                restarts: model.restarts,
                sessions: model.sessions,
                next_session_num: model.next_session_num,
                qotd: model.qotd,
                stream_entries: model.stream_entries,
                challenge: model.challenge,
                steps: model.steps + 1,
                last_msg: "UNKNOWN command '${Line.sanitize(low_cmd)}'; nothing changed. Type help. ${buttons_line(model.challenge)}",
            }
        }
    }
}

notice : Model, Str -> Model
notice = |model, msg| with_challenge(model, model.challenge, msg)

join_args = |cmd| {
    a0 = Line.arg(cmd, 0) ?? ""
    a1 = Line.arg(cmd, 1) ?? ""
    a2 = Line.arg(cmd, 2) ?? ""
    a3 = Line.arg(cmd, 3) ?? ""
    a4 = Line.arg(cmd, 4) ?? ""
    a5 = Line.arg(cmd, 5) ?? ""
    parts = [a0, a1, a2, a3, a4, a5]
    Str.join_with(List.keep_if(parts, |x| x != ""), " ")
}

is_digits : Str -> Bool
is_digits = |s| s != "" and List.all(Str.to_utf8(s), |b| b >= 48 and b <= 57)

starts_with_bracket : Str -> Bool
starts_with_bracket = |s| match Str.to_utf8(s) {
    [91, ..] => Bool.True
    _ => Bool.False
}

strip_button_chars : Str -> Str
strip_button_chars = |s| RocText.text_of(strip_button_bytes(Str.to_utf8(s)))

strip_button_bytes : List(U8) -> List(U8)
strip_button_bytes = |bytes| match bytes {
    [] => []
    [b, .. as rest] => if b == 91 or b == 93 or b == 43 {
        strip_button_bytes(rest)
    } else {
        List.prepend(strip_button_bytes(rest), b)
    }
}

# --- Challenge game: pick the correct region/setting for each scenario ---
# Deterministic escalating rounds: goal and base points rise each round,
# the scenario sequence starts further into the bank, 3 strikes lose.

challenge_goal : U64 -> U64
challenge_goal = |round| 30 + (if round > 1 { (round - 1) * 20 } else { 0 })

challenge_base : U64 -> U64
challenge_base = |round| 10 + (if round > 1 { (round - 1) * 5 } else { 0 })

max_lives : U64 -> U64
max_lives = |round| if round >= 4 { 2 } else { 3 }

hint_cost : U64 -> U64
hint_cost = |round| 5 + (if round > 1 { (round - 1) * 5 } else { 0 })

wrong_penalty : U64 -> U64
wrong_penalty = |round| 3 + (if round > 1 { round - 1 } else { 0 })

challenge_grade : Challenge -> Str
challenge_grade = |ch| {
    if ch.status == "won" and ch.lives == max_lives(ch.round) and ch.hints_used == 0 {
        "S"
    } else if ch.status == "won" and ch.lives >= 2 {
        "A"
    } else if ch.status == "won" {
        "B"
    } else if ch.status == "lost" and ch.score * 2 >= ch.goal {
        "C"
    } else if ch.status == "lost" {
        "D"
    } else {
        "-"
    }
}

goal_line : Challenge -> Str
goal_line = |ch| "GOAL: reach ${U64.to_str(ch.goal)} points in round ${U64.to_str(ch.round)} before ${U64.to_str(max_lives(ch.round))} strikes. DANGER: wrong answer -${U64.to_str(wrong_penalty(ch.round))} points + strike (correct answer withheld); hint costs ${U64.to_str(hint_cost(ch.round))} and needs that much score (no free hints); quit mid-round forfeits score and counts as a loss."

buttons_line : Challenge -> Str
buttons_line = |ch| {
    if ch.status == "playing" {
        "Buttons: [Challenge] [Hint] [Quit] [Answer discover] [Answer qotd] [Answer explore_graph] [Answer stream] [Answer apps] [Answer sm] [Answer xl] [Answer drawer] [Answer launch] [Answer tick]"
    } else if ch.status == "won" or ch.status == "lost" {
        "Buttons: [Next] [Restart] [Quit] [Help]"
    } else {
        "Buttons: [Challenge] [Restart] [Help]"
    }
}

idle_challenge : U64, U64 -> Challenge
idle_challenge = |banked, q_idx| {
    active: Bool.False,
    status: "idle",
    round: 1,
    score: 0,
    banked: banked,
    goal: challenge_goal(1),
    lives: 3,
    strikes: 0,
    streak: 0,
    q_idx: q_idx,
    hint_shown: Bool.False,
    hint_text: "",
    hints_used: 0,
}

fresh_challenge : U64, U64, U64 -> Challenge
fresh_challenge = |round, banked, q_idx| {
    active: Bool.True,
    status: "playing",
    round: round,
    score: 0,
    banked: banked,
    goal: challenge_goal(round),
    lives: max_lives(round),
    strikes: 0,
    streak: 0,
    q_idx: q_idx,
    hint_shown: Bool.False,
    hint_text: "",
    hints_used: 0,
}

wrap_q : U64 -> U64
wrap_q = |idx| if idx >= 10 { wrap_q(idx - 10) } else { idx }

challenge_question : U64 -> ChallengeQuestion
challenge_question = |idx| {
    q = wrap_q(idx)
    if q == 0 {
        {
            prompt: "You want merged Recent + Recommendations + Live Activity. Which region?",
            answer: "discover",
            hint: "Hint: it merges three feeds (Recent, Recommendations, Live Activity).",
        }
    } else if q == 1 {
        {
            prompt: "You want the daily quote banner. Which region?",
            answer: "qotd",
            hint: "Hint: the banner shows the quote of the day.",
        }
    } else if q == 2 {
        {
            prompt: "You want the file Explorer beside the D5 polar radial graph. Which region?",
            answer: "explore_graph",
            hint: "Hint: it is the center primary pane with the graph.",
        }
    } else if q == 3 {
        {
            prompt: "You want the global all-id interactive stream. Which region?",
            answer: "stream",
            hint: "Hint: irc, forums, microblog and app_result entries flow there.",
        }
    } else if q == 4 {
        {
            prompt: "You want open app tabs and background sessions. Which region?",
            answer: "apps",
            hint: "Hint: its label mentions BG and it holds the embed pane.",
        }
    } else if q == 5 {
        {
            prompt: "A narrow phone layout needs the smallest responsive breakpoint. Which setting?",
            answer: "sm",
            hint: "Hint: breakpoints run xl, lg, md, then this smallest one.",
        }
    } else if q == 6 {
        {
            prompt: "A wide desktop layout should use the largest responsive breakpoint. Which setting?",
            answer: "xl",
            hint: "Hint: it is the default breakpoint this view starts in.",
        }
    } else if q == 7 {
        {
            prompt: "You want to toggle the navigation drawer open or closed. Which command?",
            answer: "drawer",
            hint: "Hint: the command is named after the sliding panel itself.",
        }
    } else if q == 8 {
        {
            prompt: "You want to start a new background app session. Which command?",
            answer: "launch",
            hint: "Hint: the same command the + Launch App button sends.",
        }
    } else {
        {
            prompt: "You want to advance every live session counter by one. Which command?",
            answer: "tick",
            hint: "Hint: like a clock, it moves all session counters forward one step.",
        }
    }
}

challenge_status_line : Challenge -> Str
challenge_status_line = |ch| {
    "Challenge round=${U64.to_str(ch.round)} goal=${U64.to_str(ch.goal)} score=${U64.to_str(ch.score)} banked=${U64.to_str(ch.banked)} lives=${U64.to_str(ch.lives)} streak=${U64.to_str(ch.streak)} hints=${U64.to_str(ch.hints_used)} grade=${challenge_grade(ch)} status=${ch.status}"
}

challenge_prompt_line : Challenge -> Str
challenge_prompt_line = |ch| {
    if ch.status == "playing" {
        q = challenge_question(ch.q_idx)
        "Scenario: ${q.prompt} Answer with: answer <region-or-setting>"
    } else if ch.status == "won" {
        "Challenge won grade=${challenge_grade(ch)}! Type next for a harder round (score banks), restart to replay this round, or quit to go back."
    } else if ch.status == "lost" {
        "Challenge lost (${U64.to_str(max_lives(ch.round))} strikes) grade=${challenge_grade(ch)}. Type next for a harder round (score banks), restart to replay this round, or quit to go back."
    } else {
        "Type challenge: pick the correct region or setting for each scenario."
    }
}

with_challenge : Model, Challenge, Str -> Model
with_challenge = |model, ch, msg| {
    active_page: model.active_page,
    breakpoint: model.breakpoint,
    drawer_open: model.drawer_open,
    restarts: model.restarts,
    sessions: model.sessions,
    next_session_num: model.next_session_num,
    qotd: model.qotd,
    stream_entries: model.stream_entries,
    steps: model.steps + 1,
    last_msg: msg,
    challenge: ch,
}

start_challenge : Model -> Model
start_challenge = |model| {
    ch = model.challenge
    if ch.status == "playing" {
        with_challenge(model, ch, "CHALLENGE already playing (not reset) ${challenge_status_line(ch)} ${challenge_prompt_line(ch)} ${buttons_line(ch)}")
    } else if ch.status == "won" or ch.status == "lost" {
        with_challenge(model, ch, "CHALLENGE round over; type next (harder), restart (replay round ${U64.to_str(ch.round)}), or quit (banks score). ${challenge_status_line(ch)} ${buttons_line(ch)}")
    } else {
        fresh = fresh_challenge(ch.round, ch.banked, ch.q_idx)
        with_challenge(model, fresh, "CHALLENGE started ${goal_line(fresh)} ${challenge_status_line(fresh)} ${challenge_prompt_line(fresh)} ${buttons_line(fresh)}")
    }
}

restart_challenge : Model -> Model
restart_challenge = |model| {
    ch = model.challenge
    if ch.status == "playing" {
        with_challenge(model, ch, "RESTART rejected mid-round (no free strike reset); finish, or quit to forfeit. ${challenge_status_line(ch)} ${buttons_line(ch)}")
    } else if ch.status == "won" or ch.status == "lost" {
        # Replay the same round, banking once; workspace setup is preserved
        # and the scenario sequence continues (no memorised replay).
        fresh = fresh_challenge(ch.round, ch.banked + ch.score, ch.q_idx)
        with_challenge(model, fresh, "CHALLENGE restarted round ${U64.to_str(ch.round)} setup preserved ${challenge_status_line(fresh)} ${challenge_prompt_line(fresh)} ${buttons_line(fresh)}")
    } else {
        fresh = fresh_challenge(ch.round, ch.banked, ch.q_idx)
        with_challenge(model, fresh, "CHALLENGE restarted setup preserved ${challenge_status_line(fresh)} ${challenge_prompt_line(fresh)} ${buttons_line(fresh)}")
    }
}

answer_matches : Str, Str -> Bool
answer_matches = |given, expected| {
    low = lowercase_ascii(given)
    if low == expected {
        Bool.True
    } else {
        match parse_page_token(low) {
            Ok(given_idx) => match parse_page_token(expected) {
                Ok(expected_idx) => given_idx == expected_idx
                Err(_) => Bool.False
            }
            Err(_) => Bool.False
        }
    }
}

answer_challenge : Model, Str -> Model
answer_challenge = |model, given| {
    ch = model.challenge
    if ch.status != "playing" {
        with_challenge(model, ch, "CHALLENGE not playing; type challenge to start. ${challenge_status_line(ch)}")
    } else if given == "" {
        with_challenge(model, ch, "CHALLENGE usage: answer <region-or-setting> ${challenge_prompt_line(ch)}")
    } else {
        q = challenge_question(ch.q_idx)
        if answer_matches(given, q.answer) {
            points = challenge_base(ch.round) + ch.streak * 2
            new_score = ch.score + points
            won = new_score >= ch.goal
            next_ch : Challenge
            next_ch = {
                active: Bool.True,
                status: if won { "won" } else { "playing" },
                round: ch.round,
                score: new_score,
                banked: ch.banked,
                goal: ch.goal,
                lives: ch.lives,
                strikes: ch.strikes,
                streak: ch.streak + 1,
                q_idx: ch.q_idx + 1,
                hint_shown: Bool.False,
                hint_text: "",
                hints_used: ch.hints_used,
            }
            verdict = if won { "CHALLENGE WON" } else { "CORRECT" }
            with_challenge(model, next_ch, "${verdict} +${U64.to_str(points)} ${challenge_status_line(next_ch)} ${challenge_prompt_line(next_ch)}")
        } else {
            new_strikes = ch.strikes + 1
            lost = new_strikes >= max_lives(ch.round)
            penalty = wrong_penalty(ch.round)
            next_ch : Challenge
            next_ch = {
                active: Bool.True,
                status: if lost { "lost" } else { "playing" },
                round: ch.round,
                score: if ch.score >= penalty { ch.score - penalty } else { 0 },
                banked: ch.banked,
                goal: ch.goal,
                lives: if lost { 0 } else { max_lives(ch.round) - new_strikes },
                strikes: new_strikes,
                streak: 0,
                q_idx: ch.q_idx + 1,
                hint_shown: Bool.False,
                hint_text: "",
                hints_used: ch.hints_used,
            }
            verdict = if lost { "CHALLENGE LOST" } else { "WRONG" }
            with_challenge(model, next_ch, "${verdict} strike=${U64.to_str(new_strikes)} -${U64.to_str(penalty)} points; correct answer withheld (hint costs ${U64.to_str(hint_cost(ch.round))}). ${challenge_status_line(next_ch)} ${challenge_prompt_line(next_ch)}")
        }
    }
}

hint_challenge : Model -> Model
hint_challenge = |model| {
    ch = model.challenge
    if ch.status != "playing" {
        with_challenge(model, ch, "CHALLENGE not playing; type challenge to start. ${challenge_status_line(ch)}")
    } else if ch.hint_shown {
        with_challenge(model, ch, "HINT already shown (no extra cost): ${ch.hint_text} ${challenge_status_line(ch)}")
    } else if ch.score < hint_cost(ch.round) {
        with_challenge(model, ch, "HINT rejected: costs ${U64.to_str(hint_cost(ch.round))} points, score is ${U64.to_str(ch.score)} (no free hints). ${challenge_status_line(ch)} ${challenge_prompt_line(ch)}")
    } else {
        q = challenge_question(ch.q_idx)
        next_ch : Challenge
        next_ch = {
            active: ch.active,
            status: ch.status,
            round: ch.round,
            score: ch.score - hint_cost(ch.round),
            banked: ch.banked,
            goal: ch.goal,
            lives: ch.lives,
            strikes: ch.strikes,
            streak: ch.streak,
            q_idx: ch.q_idx,
            hint_shown: Bool.True,
            hint_text: q.hint,
            hints_used: ch.hints_used + 1,
        }
        with_challenge(model, next_ch, "HINT (-${U64.to_str(hint_cost(ch.round))} points) ${q.hint} ${challenge_status_line(next_ch)} ${challenge_prompt_line(next_ch)}")
    }
}

next_challenge : Model -> Model
next_challenge = |model| {
    ch = model.challenge
    if ch.status == "won" or ch.status == "lost" {
        fresh = fresh_challenge(ch.round + 1, ch.banked + ch.score, ch.q_idx)
        with_challenge(model, fresh, "CHALLENGE next round banked=${U64.to_str(fresh.banked)} ${goal_line(fresh)} ${challenge_status_line(fresh)} ${challenge_prompt_line(fresh)}")
    } else {
        with_challenge(model, ch, "CHALLENGE next is available after a win or loss. ${challenge_status_line(ch)} ${challenge_prompt_line(ch)}")
    }
}

quit_challenge : Model -> Model
quit_challenge = |model| {
    ch = model.challenge
    if ch.status == "playing" {
        lost : Challenge
        lost = {
            active: Bool.True,
            status: "lost",
            round: ch.round,
            score: 0,
            banked: ch.banked,
            goal: ch.goal,
            lives: 0,
            strikes: max_lives(ch.round),
            streak: 0,
            q_idx: ch.q_idx + 1,
            hint_shown: Bool.False,
            hint_text: "",
            hints_used: ch.hints_used,
        }
        with_challenge(model, lost, "CHALLENGE quit mid-round: score forfeited, counts as a loss grade=D. Type next, restart, or quit again to bank and leave. ${challenge_status_line(lost)} ${buttons_line(lost)}")
    } else {
        idle : Challenge
        idle = {
            active: Bool.False,
            status: "idle",
            round: ch.round,
            score: 0,
            banked: ch.banked + ch.score,
            goal: ch.goal,
            lives: max_lives(ch.round),
            strikes: 0,
            streak: 0,
            q_idx: ch.q_idx,
            hint_shown: Bool.False,
            hint_text: "",
            hints_used: 0,
        }
        with_challenge(model, idle, "CHALLENGE quit; score banked, back to workspace. PAGE: ${page_name(model.active_page)} banked=${U64.to_str(idle.banked)} restarts=${U64.to_str(model.restarts)} ${buttons_line(idle)}")
    }
}

apply_breakpoint : Model, Str -> Model
apply_breakpoint = |model, raw_bp| {
    low = lowercase_ascii(raw_bp)
    if low != "xl" and low != "lg" and low != "md" and low != "sm" {
        notice(model, "BP unknown '${Line.sanitize(raw_bp)}'; breakpoint unchanged (${model.breakpoint}). Try bp xl|lg|md|sm.")
    } else {
    norm = low
    {
        active_page: model.active_page,
        breakpoint: norm,
        drawer_open: model.drawer_open,
        restarts: model.restarts,
        sessions: model.sessions,
        next_session_num: model.next_session_num,
        qotd: model.qotd,
        stream_entries: model.stream_entries,
        challenge: model.challenge,
        steps: model.steps + 1,
        last_msg: "BP ${norm} PAGE: ${page_name(model.active_page)} restarts=${U64.to_str(model.restarts)}",
    }
    }
}

# --- Views (Zero-ESC Semantic JSON v1 & Line-Sanitized Stdio) ---

view : Model -> Str
view = |model| layout(model, 0, 0)

layout : Model, U64, U64 -> Str
layout = |model, width, _height| {
    # The host controls presentation. Commands and snapshots control the preview.
    host = if width == 0 {
        ""
    } else {
        w = width.to_u32_wrap()
        bp = if w >= 200.U32 { Layout.breakpoint_px(w) } else { Layout.breakpoint_cols(w) }
        " host bp=${bp_to_str(bp)}"
    }
    cur_page_name = page_name(model.active_page)
    pages = Layout.split_for_breakpoint(Layout.preset_id_default_home, parse_bp(model.breakpoint))
    groups = List.map(pages, |p| List.map(Layout.collect_slots(p.root), |slot| slot.slot_id))
    slots = List.first(List.keep_if(groups, |ids| List.contains(ids, cur_page_name))) ?? []
    slot_summary = U64.to_str(List.len(slots))
    regions = Str.join_with(slots, ", ")
    drawer = if model.drawer_open { "open" } else { "closed" }
    bg_count_str = U64.to_str(List.len(model.sessions))
    restarts_str = U64.to_str(model.restarts)

    stream_items = List.map(model.stream_entries, |entry| Ui.item_text(Line.sanitize(entry)))
    session_items = List.map(model.sessions, |s| {
        Ui.item_text("${s.app_id} (${s.session_id}@${s.slot_id} #${U64.to_str(s.counter)}) [${s.status}]")
    })

    page_tabs = [
        Ui.tab("[1:Explore+Graph]", model.active_page == 0, "1"),
        Ui.tab("[2:Stream]", model.active_page == 1, "2"),
        Ui.tab("[3:Discover]", model.active_page == 2, "3"),
        Ui.tab("[4:Apps/BG]", model.active_page == 3, "4"),
        Ui.tab("[5:QOTD]", model.active_page == 4, "5"),
    ]

    doc = Ui.doc(
        "id Default View",
        Ui.document([
            Ui.page("id Default Workspace", [
                Ui.heading(1, "id Default Layout View"),
                Ui.status_bar_text(
                    "Workspace",
                    "PAGE: ${cur_page_name} simulated bp=${model.breakpoint} slots=${slot_summary} (${regions}) drawer=${drawer}${host} Background (${bg_count_str}) restarts=${restarts_str} purity=pure",
                ),
                Ui.tabs("Regions", page_tabs),
                Ui.panel("[5:QOTD]", [
                    Ui.text(Line.sanitize(model.qotd)),
                ]),
                Ui.panel("[2:Stream]", [
                    Ui.list("unordered", stream_items),
                ]),
                Ui.panel("[1:Explore+Graph]", [
                    Ui.text("D5 Polar Graph & File Explorer (center primary pane)"),
                    Ui.list("unordered", [
                        Ui.item_text("obj-root (ring=0 angle=0)"),
                        Ui.item_text("architecture.md"),
                        Ui.item_text("roadmap.deck"),
                    ]),
                ]),
                Ui.panel("[3:Discover]", [
                    Ui.list("unordered", [
                        Ui.item_text("Recent: Architecture Guide"),
                        Ui.item_text("Recommendation: Spec Excerpt"),
                        Ui.item_text("Live Activity: bob replied to Root Design Note"),
                    ]),
                ]),
                Ui.panel("[4:Apps/BG]", [
                    Ui.text("Background (${bg_count_str}) restarts=${restarts_str}"),
                    Ui.list("unordered", session_items),
                    Ui.embed_slot({
                        kind: "wasm",
                        app_id: "default-view",
                        slot: "child-embed-pane",
                        mode: "embed",
                        src: "/static/default-view-web.wasm",
                        caps: ["layout.self"],
                        fallback: "Pure semantic fallback for embedded child pane.",
                    }),
                ]),
                Ui.panel("Challenge", [
                    Ui.text(Line.sanitize(challenge_status_line(model.challenge))),
                    Ui.text(Line.sanitize(challenge_prompt_line(model.challenge))),
                    Ui.text(Line.sanitize(goal_line(model.challenge))),
                    Ui.text(Line.sanitize(if model.challenge.hint_text == "" { "Hint costs ${U64.to_str(hint_cost(model.challenge.round))} points and needs that much score." } else { model.challenge.hint_text })),
                    Ui.text(buttons_line(model.challenge)),
                ]),
                Ui.note(Line.sanitize(model.last_msg)),
            ]),
        ]),
        [
            Ui.action("page_1", "1", "[1:Explore+Graph]"),
            Ui.action("page_2", "2", "[2:Stream]"),
            Ui.action("page_3", "3", "[3:Discover]"),
            Ui.action("page_4", "4", "[4:Apps/BG]"),
            Ui.action("page_5", "5", "[5:QOTD]"),
            Ui.action("launch", "launch decks", "+ Launch App"),
            Ui.action("challenge", "challenge", "[Challenge]"),
            Ui.action("hint", "hint", "[Hint]"),
            Ui.action("next", "next", "[Next]"),
            Ui.action("restart", "restart", "[Restart]"),
            Ui.action("quit", "quit", "[Quit]"),
            Ui.action("help", "help", "[Help]"),
        ],
    )
    Ui.render_json(doc)
}

stdio_view : Model -> Str
stdio_view = |model| {
    cur_name = page_name(model.active_page)
    cur_lbl = page_label(model.active_page)
    bg_count_str = U64.to_str(List.len(model.sessions))
    restarts_str = U64.to_str(model.restarts)
    lines = [
        "ID DEFAULT VIEW bp=${model.breakpoint} active=${cur_lbl} restarts=${restarts_str}",
        "PAGE: ${cur_name}",
        "[5:QOTD] ${Line.sanitize(model.qotd)}",
        "[1:Explore+Graph] D5 Polar Graph + File Explorer (obj-root ring=0 angle=0)",
        "[2:Stream] entries=${U64.to_str(List.len(model.stream_entries))} (irc/forums/microblog/app_result)",
        "[3:Discover] Recent + Recommendations + Live Activity",
        "[4:Apps/BG] Background (${bg_count_str}) mode=embed restarts=${restarts_str}",
        Line.sanitize(challenge_status_line(model.challenge)),
        Line.sanitize(challenge_prompt_line(model.challenge)),
        Line.sanitize(goal_line(model.challenge)),
        buttons_line(model.challenge),
        Line.sanitize(model.last_msg),
    ]
    Line.format_lines(lines)
}

records : Model -> Str
records = |model| {
    sessions_json = List.map(model.sessions, |s| {
        RocJson.Object([
            { key: "session_id", value: RocJson.String(s.session_id) },
            { key: "slot_id", value: RocJson.String(s.slot_id) },
            { key: "app_id", value: RocJson.String(s.app_id) },
            { key: "counter", value: RocJson.Number(U64.to_str(s.counter)) },
            { key: "restarts", value: RocJson.Number(U64.to_str(s.restarts)) },
            { key: "status", value: RocJson.String(s.status) },
        ])
    })
    RocJson.encode_or(
        RocJson.Object([
            { key: "app_id", value: RocJson.String("default-view") },
            { key: "preset", value: RocJson.String("id_default_home") },
            { key: "purity", value: RocJson.String("pure") },
            { key: "breakpoint", value: RocJson.String(model.breakpoint) },
            { key: "active_page", value: RocJson.String(page_name(model.active_page)) },
            { key: "active_page_idx", value: RocJson.Number(U64.to_str(model.active_page)) },
            { key: "restarts", value: RocJson.Number(U64.to_str(model.restarts)) },
            { key: "drawer_open", value: RocJson.Bool(model.drawer_open) },
            { key: "bg_count", value: RocJson.Number(U64.to_str(List.len(model.sessions))) },
            { key: "sessions", value: RocJson.Array(sessions_json) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
            { key: "score", value: RocJson.Number(U64.to_str(model.challenge.banked + model.challenge.score)) },
            { key: "challenge_score", value: RocJson.Number(U64.to_str(model.challenge.score)) },
            { key: "challenge_banked", value: RocJson.Number(U64.to_str(model.challenge.banked)) },
            { key: "challenge_goal", value: RocJson.Number(U64.to_str(model.challenge.goal)) },
            { key: "challenge_round", value: RocJson.Number(U64.to_str(model.challenge.round)) },
            { key: "challenge_lives", value: RocJson.Number(U64.to_str(model.challenge.lives)) },
            { key: "challenge_streak", value: RocJson.Number(U64.to_str(model.challenge.streak)) },
            { key: "challenge_status", value: RocJson.String(model.challenge.status) },
            { key: "challenge_grade", value: RocJson.String(challenge_grade(model.challenge)) },
            { key: "challenge_hints_used", value: RocJson.Number(U64.to_str(model.challenge.hints_used)) },
            { key: "qotd_uri", value: RocJson.String(QotdApi.to_uri(default_qotd_date)) },
            { key: "qotd_ref", value: RocJson.String(QotdApi.to_transclude_ref(default_qotd_date)) },
        ]),
    "{}")
}

default_qotd_date : Str
default_qotd_date = "2026-11-30"

snapshot : Model -> Str
snapshot = |model| {
    sessions_json = List.map(model.sessions, |s| {
        RocJson.Object([
            { key: "session_id", value: RocJson.String(s.session_id) },
            { key: "slot_id", value: RocJson.String(s.slot_id) },
            { key: "app_id", value: RocJson.String(s.app_id) },
            { key: "counter", value: RocJson.Number(U64.to_str(s.counter)) },
            { key: "restarts", value: RocJson.Number(U64.to_str(s.restarts)) },
            { key: "status", value: RocJson.String(s.status) },
        ])
    })
    entries_json = List.map(model.stream_entries, |e| RocJson.String(e))
    RocJson.encode_or(
        RocJson.Object([
            { key: "v", value: RocJson.Number("1") },
            { key: "active_page", value: RocJson.Number(U64.to_str(model.active_page)) },
            { key: "breakpoint", value: RocJson.String(model.breakpoint) },
            { key: "drawer_open", value: RocJson.Bool(model.drawer_open) },
            { key: "restarts", value: RocJson.Number(U64.to_str(model.restarts)) },
            { key: "sessions", value: RocJson.Array(sessions_json) },
            { key: "next_session_num", value: RocJson.Number(U64.to_str(model.next_session_num)) },
            { key: "qotd", value: RocJson.String(model.qotd) },
            { key: "stream_entries", value: RocJson.Array(entries_json) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
            { key: "last_msg", value: RocJson.String(model.last_msg) },
            { key: "challenge_active", value: RocJson.Bool(model.challenge.active) },
            { key: "challenge_status", value: RocJson.String(model.challenge.status) },
            { key: "challenge_round", value: RocJson.Number(U64.to_str(model.challenge.round)) },
            { key: "challenge_score", value: RocJson.Number(U64.to_str(model.challenge.score)) },
            { key: "challenge_banked", value: RocJson.Number(U64.to_str(model.challenge.banked)) },
            { key: "challenge_goal", value: RocJson.Number(U64.to_str(model.challenge.goal)) },
            { key: "challenge_lives", value: RocJson.Number(U64.to_str(model.challenge.lives)) },
            { key: "challenge_strikes", value: RocJson.Number(U64.to_str(model.challenge.strikes)) },
            { key: "challenge_streak", value: RocJson.Number(U64.to_str(model.challenge.streak)) },
            { key: "challenge_q_idx", value: RocJson.Number(U64.to_str(model.challenge.q_idx)) },
            { key: "challenge_hint_shown", value: RocJson.Bool(model.challenge.hint_shown) },
            { key: "challenge_hint_text", value: RocJson.String(model.challenge.hint_text) },
            { key: "challenge_hints_used", value: RocJson.Number(U64.to_str(model.challenge.hints_used)) },
        ]),
    "{}")
}

restore : Str -> Model
restore = |raw| {
    match RocJson.decode(raw) {
        Err(_) => init(0)
        Ok(obj) => {
            ver = RocJson.get_digits_u64_or(obj, "v", 19, 0)
            if ver != 1 {
                init(0)
            } else {
                base = init(0)
                active_page_raw = RocJson.get_digits_u64_or(obj, "active_page", 19, 0)
                active_page = if active_page_raw > 4 { 0 } else { active_page_raw }
                breakpoint = normalize_bp(RocJson.get_string_or(obj, "breakpoint", "xl"))
                drawer_open = RocJson.get_bool_or(obj, "drawer_open", Bool.False)
                restarts = RocJson.get_digits_u64_or(obj, "restarts", 19, 0)
                sessions_dec = decode_sessions(obj)
                sessions = if List.is_empty(sessions_dec) { base.sessions } else { sessions_dec }
                next_session_num_raw = RocJson.get_digits_u64_or(obj, "next_session_num", 19, base.next_session_num)
                next_session_num = if next_session_num_raw < 2 { 2 } else if next_session_num_raw > 100000 { 100000 } else { next_session_num_raw }
                qotd = RocJson.get_string_or(obj, "qotd", base.qotd)
                entries_dec = decode_str_list(obj, "stream_entries")
                stream_entries = if List.is_empty(entries_dec) { base.stream_entries } else { entries_dec }
                steps = RocJson.get_digits_u64_or(obj, "steps", 19, 0)
                last_msg = RocJson.get_string_or(obj, "last_msg", base.last_msg)
                # Forged snapshots are clamped/re-derived, never trusted:
                # goal/lives/active/hint text come from round+strikes+status.
                ch_round_raw = RocJson.get_digits_u64_or(obj, "challenge_round", 19, base.challenge.round)
                ch_round = if ch_round_raw == 0 { 1 } else if ch_round_raw > 20 { 20 } else { ch_round_raw }
                ch_status_raw = RocJson.get_string_or(obj, "challenge_status", "idle")
                ch_score_raw = RocJson.get_digits_u64_or(obj, "challenge_score", 19, 0)
                ch_score = if ch_score_raw > 10000 { 10000 } else { ch_score_raw }
                ch_banked_raw = RocJson.get_digits_u64_or(obj, "challenge_banked", 19, 0)
                ch_banked = if ch_banked_raw > 100000 { 100000 } else { ch_banked_raw }
                ch_strikes_raw = RocJson.get_digits_u64_or(obj, "challenge_strikes", 19, 0)
                ch_strikes = if ch_strikes_raw > max_lives(ch_round) { max_lives(ch_round) } else { ch_strikes_raw }
                ch_goal = challenge_goal(ch_round)
                ch_status = if ch_status_raw == "won" and ch_score >= ch_goal {
                    "won"
                } else if ch_status_raw == "lost" and ch_strikes >= max_lives(ch_round) {
                    "lost"
                } else if ch_status_raw == "playing" or ch_status_raw == "won" or ch_status_raw == "lost" {
                    if ch_strikes >= max_lives(ch_round) { "lost" } else if ch_score >= ch_goal { "won" } else { "playing" }
                } else {
                    "idle"
                }
                ch_q_raw = RocJson.get_digits_u64_or(obj, "challenge_q_idx", 19, 0)
                ch_q_idx = if ch_q_raw > 100 { 100 } else { ch_q_raw }
                ch_streak_raw = RocJson.get_digits_u64_or(obj, "challenge_streak", 19, 0)
                ch_hint_shown = RocJson.get_bool_or(obj, "challenge_hint_shown", Bool.False) and ch_status == "playing"
                ch_hints_raw = RocJson.get_digits_u64_or(obj, "challenge_hints_used", 19, 0)
                challenge : Challenge
                challenge = {
                    active: ch_status != "idle",
                    status: ch_status,
                    round: ch_round,
                    score: if ch_status == "idle" { 0 } else { ch_score },
                    banked: ch_banked,
                    goal: ch_goal,
                    lives: max_lives(ch_round) - ch_strikes,
                    strikes: ch_strikes,
                    streak: if ch_streak_raw > 20 { 20 } else { ch_streak_raw },
                    q_idx: ch_q_idx,
                    hint_shown: ch_hint_shown,
                    hint_text: if ch_hint_shown { (challenge_question(ch_q_idx)).hint } else { "" },
                    hints_used: if ch_hints_raw > 100 { 100 } else { ch_hints_raw },
                }
                {
                    active_page,
                    breakpoint,
                    drawer_open,
                    restarts,
                    sessions,
                    next_session_num,
                    qotd,
                    stream_entries,
                    steps,
                    last_msg,
                    challenge,
                }
            }
        }
    }
}

# --- Wasm32-safe helpers ---

normalize_bp : Str -> Str
normalize_bp = |s| {
    low = lowercase_ascii(s)
    if low == "lg" or low == "md" or low == "sm" { low } else { "xl" }
}

parse_bp = |s| {
    low = lowercase_ascii(s)
    if low == "lg" {
        LG
    } else if low == "md" {
        MD
    } else if low == "sm" {
        SM
    } else {
        XL
    }
}

bp_to_str = |bp| match bp {
    XL => "xl"
    LG => "lg"
    MD => "md"
    SM => "sm"
}

decode_sessions : RocJson -> List(SessionEntry)
decode_sessions = |obj| match RocJson.get(obj, "sessions") {
    Ok(arr_val) => match RocJson.as_array(arr_val) {
        Ok(items) => List.map(items, |it| {
            session_id: RocJson.get_string_or(it, "session_id", "sess-initial-1"),
            slot_id: RocJson.get_string_or(it, "slot_id", "slot-1"),
            app_id: RocJson.get_string_or(it, "app_id", "docs-viewer"),
            counter: RocJson.get_digits_u64_or(it, "counter", 19, 1),
            restarts: RocJson.get_digits_u64_or(it, "restarts", 19, 0),
            status: RocJson.get_string_or(it, "status", "foreground"),
        })
        Err(_) => []
    }
    Err(_) => []
}

decode_str_list : RocJson, Str -> List(Str)
decode_str_list = |obj, key| match RocJson.get(obj, key) {
    Ok(arr_val) => match RocJson.as_array(arr_val) {
        Ok(items) => List.map(items, |it| match RocJson.as_string(it) {
            Ok(s) => s
            Err(_) => ""
        })
        Err(_) => []
    }
    Err(_) => []
}

parse_u32_or : Str, U32 -> U32
parse_u32_or = |s, fallback| RocText.digits_u64_or(s, 19, fallback.to_u64()).to_u32_wrap()

lowercase_ascii : Str -> Str
lowercase_ascii = |s| {
    bytes = Str.to_utf8(s)
    RocText.text_of(List.map(bytes, |b| if b >= 65 and b <= 90 { b + 32 } else { b }))
}

# --- Inline expect tests ---

expect {
    m0 = init(0)
    v = view(m0)
    sv = stdio_view(m0)
    Str.contains(v, "\"kind\":\"semantic\"")
    and Str.contains(v, "[1:Explore+Graph]")
    and Str.contains(v, "[2:Stream]")
    and Str.contains(v, "[3:Discover]")
    and Str.contains(v, "[4:Apps/BG]")
    and Str.contains(v, "[5:QOTD]")
    and Str.contains(v, "restarts=0")
    and !(Line.has_escape(v))
    and !(Line.has_escape(sv))
}

expect {
    m1 = update(init(0), 1, "1")
    m2 = update(m1, 1, "2")
    m3 = update(m2, 1, "3")
    m4 = update(m3, 1, "4")
    m5 = update(m4, 1, "5")
    Str.contains(stdio_view(m1), "PAGE: explore_graph")
    and Str.contains(stdio_view(m2), "PAGE: stream")
    and Str.contains(stdio_view(m3), "PAGE: discover")
    and Str.contains(stdio_view(m4), "PAGE: apps")
    and Str.contains(stdio_view(m5), "PAGE: qotd")
    and m5.restarts == 0
}

expect {
    m1 = update(update(init(0), 1, "launch decks"), 1, "tick")
    rt = restore(snapshot(m1))
    bad = restore("<<<corrupt>>>")
    snapshot(rt) == snapshot(m1)
    and view(rt) == view(m1)
    and List.len(m1.sessions) == 2
    and m1.restarts == 0
    and bad.active_page == 0
}

expect {
    # Challenge win: discover (10) + qotd (12) + explore_graph (14) = 36 >= goal 30.
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer discover")
    m3 = update(m2, 1, "answer qotd")
    m4 = update(m3, 1, "answer 1")
    v = view(m4)
    m1.challenge.status == "playing"
    and m4.challenge.status == "won"
    and m4.challenge.score == 36
    and m4.challenge.streak == 3
    and m4.challenge.lives == 3
    and Str.contains(v, "round=1")
    and Str.contains(v, "goal=30")
    and Str.contains(v, "score=36")
    and Str.contains(v, "lives=3")
    and Str.contains(v, "streak=3")
    and Str.contains(v, "Buttons: [Next] [Restart] [Quit] [Help]")
    and Str.contains(v, "GOAL:")
    and Str.contains(v, "DANGER:")
    and Str.contains(v, "grade=S")
    and Str.contains(stdio_view(m4), "Buttons: [Next] [Restart] [Quit] [Help]")
    and Str.contains(records(m4), "\"score\":36")
    and !(Line.has_escape(v))
}

expect {
    # Challenge lose: one correct (10), then 3 strikes at -3 each (score 1); next banks and hardens.
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer discover")
    m3 = update(m2, 1, "answer nope")
    m4 = update(m3, 1, "answer nope")
    m5 = update(m4, 1, "answer nope")
    m6 = update(m5, 1, "next")
    m3.challenge.lives == 2
    and m3.challenge.streak == 0
    and m5.challenge.status == "lost"
    and m5.challenge.lives == 0
    and m5.challenge.strikes == 3
    and m6.challenge.status == "playing"
    and m6.challenge.round == 2
    and m6.challenge.goal == 50
    and m6.challenge.banked == 1
    and m6.challenge.score == 0
    and m6.challenge.lives == 3
}

expect {
    # Hint costs 5 points once per scenario and gives a real clue; quit goes back.
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer discover")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "hint")
    m5 = update(m4, 1, "quit")
    m6 = update(m5, 1, "quit")
    m7 = update(m6, 1, "quit")
    m2.challenge.score == 10
    and m3.challenge.score == 5
    and Str.contains(m3.challenge.hint_text, "quote of the day")
    and Str.contains(view(m3), "score=5")
    and m4.challenge.score == 5
    and m5.challenge.status == "lost"
    and m5.challenge.score == 0
    and m6.challenge.status == "idle"
    and !(m6.challenge.active)
    and Str.contains(m7.last_msg, "BYE")
}

expect {
    # Next after a win: banks 36, round 2 is harder (goal 50, base 15) and
    # the deterministic sequence continues at stream/apps/sm.
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer discover")
    m3 = update(m2, 1, "answer qotd")
    m4 = update(m3, 1, "answer explore_graph")
    m5 = update(m4, 1, "next")
    m6 = update(m5, 1, "answer stream")
    m7 = update(m6, 1, "answer apps")
    m8 = update(m7, 1, "answer sm")
    rt = restore(snapshot(m8))
    m5.challenge.round == 2
    and m5.challenge.banked == 36
    and m5.challenge.goal == 50
    and m6.challenge.score == 15
    and m8.challenge.status == "won"
    and m8.challenge.score == 51
    and snapshot(rt) == snapshot(m8)
    and rt.challenge.banked == 36
}

expect {
    # Legacy snapshot (pre-challenge, no challenge_* keys) still restores.
    legacy = "{\"v\":1,\"active_page\":2,\"breakpoint\":\"lg\",\"drawer_open\":true,\"restarts\":0,\"sessions\":[{\"session_id\":\"sess-initial-1\",\"slot_id\":\"slot-1\",\"app_id\":\"docs-viewer\",\"counter\":1,\"restarts\":0,\"status\":\"foreground\"}],\"next_session_num\":2,\"qotd\":\"q\",\"stream_entries\":[\"[chat] alice: hi\"],\"steps\":7,\"last_msg\":\"PAGE: discover restarts=0\"}"
    m = restore(legacy)
    m.active_page == 2
    and m.breakpoint == "lg"
    and m.steps == 7
    and m.challenge.status == "idle"
    and m.challenge.score == 0
    and m.challenge.round == 1
    and m.challenge.goal == 30
    and m.challenge.lives == 3
    and Str.contains(snapshot(m), "\"challenge_score\":0")
    and Str.contains(view(m), "Buttons: [Challenge] [Restart] [Help]")
}

expect {
    # Verbatim Buttons work typed, case/aliases canonicalise, tabs too.
    m1 = update(init(0), 1, "[Challenge]")
    m2 = update(m1, 1, "[Answer discover]")
    m3 = update(m2, 1, "ANSWER QOTD")
    m4 = update(init(0), 1, "[3:Discover]")
    m5 = update(init(0), 1, "+ Launch App")
    m1.challenge.status == "playing"
    and Str.contains(stdio_view(m1), "Buttons: [Challenge] [Hint] [Quit] [Answer discover]")
    and m2.challenge.score == 10
    and m3.challenge.score == 22
    and m4.active_page == 2
    and List.len(m5.sessions) == 2
}

expect {
    # No free hint, no answer leak, no mid-round restart/quit strike-reset,
    # no terminal challenge round-1 bank farming.
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "hint")
    m3 = update(m2, 1, "answer nope")
    m4 = update(m3, 1, "restart")
    m5 = update(m4, 1, "quit")
    m6 = update(m5, 1, "challenge")
    Str.contains(m2.last_msg, "HINT rejected")
    and !(m2.challenge.hint_shown)
    and m3.challenge.strikes == 1
    and !(Str.contains(m3.last_msg, "discover"))
    and Str.contains(m4.last_msg, "RESTART rejected")
    and m4.challenge.strikes == 1
    and m5.challenge.status == "lost"
    and m5.challenge.score == 0
    and Str.contains(m6.last_msg, "round over")
    and m6.challenge.status == "lost"
}

expect {
    # Silent rejections now notice and change nothing; post keeps all words.
    m0 = update(init(0), 1, "3")
    m1 = update(m0, 1, "page bogus")
    m2 = update(m1, 1, "bp huge")
    m3 = update(m2, 1, "frobnicate")
    m4 = update(m3, 1, "post hello brave world")
    m5 = update(m4, 1, "post")
    m1.active_page == 2
    and Str.contains(m1.last_msg, "PAGE unknown")
    and m2.breakpoint == "xl"
    and Str.contains(m2.last_msg, "BP unknown")
    and Str.contains(m3.last_msg, "UNKNOWN command")
    and Str.contains(stdio_view(m4), "entries=5")
    and Str.contains(snapshot(m4), "hello brave world")
    and Str.contains(m5.last_msg, "POST usage")
}

expect {
    # Restart after a win replays the same round, banks once, keeps setup;
    # quit after a win banks instead of forfeiting.
    m1 = update(update(init(0), 1, "3"), 1, "bp lg")
    m2 = update(m1, 1, "challenge")
    m3 = update(update(update(m2, 1, "answer discover"), 1, "answer qotd"), 1, "answer explore_graph")
    m4 = update(m3, 1, "restart")
    m5 = update(update(update(m4, 1, "answer stream"), 1, "answer apps"), 1, "answer sm")
    m6 = update(m5, 1, "quit")
    m3.challenge.status == "won"
    and m4.challenge.round == 1
    and m4.challenge.banked == 36
    and m4.challenge.score == 0
    and m4.active_page == 2
    and m4.breakpoint == "lg"
    and m5.challenge.status == "won"
    and m6.challenge.status == "idle"
    and m6.challenge.banked == 72
}

expect {
    # Forged snapshot is clamped/re-derived; seed rotates the first scenario.
    forged = "{\"v\":1,\"active_page\":2,\"breakpoint\":\"lg\",\"challenge_status\":\"won\",\"challenge_round\":999,\"challenge_score\":5,\"challenge_banked\":999999999,\"challenge_goal\":1,\"challenge_lives\":999,\"challenge_strikes\":0,\"challenge_streak\":999,\"challenge_q_idx\":999999,\"challenge_hint_shown\":true,\"challenge_hint_text\":\"answer is discover\"}"
    m = restore(forged)
    seeded = update(init(1), 1, "challenge")
    m.challenge.round == 20
    and m.challenge.goal == 410
    and m.challenge.status == "playing"
    and m.challenge.banked == 100000
    and m.challenge.streak == 20
    and m.challenge.q_idx == 100
    and m.challenge.lives == 2
    and !(Str.contains(m.challenge.hint_text, "discover"))
    and Str.contains(seeded.last_msg, "daily quote")
}

expect {
    # Escalation: round 4 has 2 lives, hint costs 20, wrong costs 6; grade D on loss.
    m1 = update(init(0), 1, "challenge")
    m2 = update(update(update(m1, 1, "answer discover"), 1, "answer qotd"), 1, "answer explore_graph")
    m3 = update(m2, 1, "next")
    m4 = update(update(update(m3, 1, "answer stream"), 1, "answer apps"), 1, "answer sm")
    m5 = update(m4, 1, "next")
    m6 = update(update(update(update(m5, 1, "answer xl"), 1, "answer drawer"), 1, "answer launch"), 1, "answer tick")
    m7 = update(m6, 1, "next")
    m8 = update(m7, 1, "answer nope")
    m9 = update(m8, 1, "answer nope")
    m7.challenge.round == 4
    and m7.challenge.lives == 2
    and Str.contains(m7.last_msg, "hint costs 20")
    and m8.challenge.strikes == 1
    and m9.challenge.status == "lost"
    and Str.contains(stdio_view(m9), "grade=D")
}

# Oracle: the home preset splits Stream out on MD/SM and Discover on LG.
expect {
    sm = update(update(init(0), 1, "bp sm"), 1, "2")
    md = update(sm, 1, "bp md")
    lg = update(update(md, 1, "bp lg"), 1, "drawer")
    Str.contains(layout(sm, 1440, 900), "PAGE: stream simulated bp=sm slots=1 (stream) drawer=closed host bp=xl")
    and Str.contains(view(md), "simulated bp=md slots=1 (stream)")
    and Str.contains(view(update(md, 1, "1")), "simulated bp=md slots=3")
    and Str.contains(view(lg), "simulated bp=lg slots=4")
    and Str.contains(view(update(lg, 1, "3")), "slots=1 (discover) drawer=open")
    and Str.contains(layout(init(0), 390, 800), "simulated bp=xl slots=5")
}

expect {
    m0 = init(0)
    Primitives.canonical_app_id("phpbb") == "forums"
        and Primitives.canonical_app_id("twitter") == "microblog"
        and Str.contains(m0.qotd, " — ")
        and Str.contains(records(m0), "\"qotd_uri\":\"id.qotd/v1:daily:${default_qotd_date}\"")
        and Str.contains(records(m0), "@ref(target=")
        and List.any(m0.stream_entries, |e| Str.starts_with(e, "[forums]"))
        and List.any(m0.stream_entries, |e| Str.starts_with(e, "[microblog]"))
}
