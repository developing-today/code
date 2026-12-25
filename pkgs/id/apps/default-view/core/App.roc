import lib.Ui
import lib.Line
import lib.RocJson
import layout.Layout
import lib.RocText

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
        qotd: "Simplicity is prerequisite for reliability. — Edsger Dijkstra",
        stream_entries: [
            "[chat] alice: Welcome to the unified ID stream!",
            "[phpbb] bob: Thread: Architecture notes for default view.",
            "[tweet] carol: Deterministic polar radial graphs shipped!",
            "[app_result] dave: chess match 1-0",
        ],
        steps: 0,
        last_msg: "READY preset=id_default_home bp=xl restarts=0",
        challenge: idle_challenge(0),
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
    clean = Line.format_line(raw_ev)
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
            tok = Line.arg(cmd, 0) ?? "1"
            match parse_page_token(tok) {
                Ok(idx) => switch_page(model, idx)
                Err(_) => switch_page(model, 0)
            }
        }
        "bp" => apply_breakpoint(model, Line.arg(cmd, 0) ?? "xl")
        "breakpoint" => apply_breakpoint(model, Line.arg(cmd, 0) ?? "xl")
        "resize" => {
            w = parse_u32_or(Line.arg(cmd, 0) ?? "1440", 1440.U32)
            bp = if w >= 200.U32 {
                Layout.breakpoint_px(w)
            } else {
                Layout.breakpoint_cols(w)
            }
            apply_breakpoint(model, bp_to_str(bp))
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
            app_id = Line.arg(cmd, 0) ?? "decks"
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
            body = Line.arg(cmd, 0) ?? ""
            next_entries = if body == "" {
                model.stream_entries
            } else {
                List.append(model.stream_entries, "[chat] user: ${Line.sanitize(body)}")
            }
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
        "answer" => answer_challenge(model, Line.arg(cmd, 0) ?? "")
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
                last_msg: "PAGE: ${page_name(model.active_page)} restarts=${U64.to_str(model.restarts)}",
            }
        }
    }
}

# --- Challenge game: pick the correct region/setting for each scenario ---
# Deterministic escalating rounds: goal and base points rise each round,
# the scenario sequence starts further into the bank, 3 strikes lose.

challenge_goal : U64 -> U64
challenge_goal = |round| 30 + (if round > 1 { (round - 1) * 20 } else { 0 })

challenge_base : U64 -> U64
challenge_base = |round| 10 + (if round > 1 { (round - 1) * 5 } else { 0 })

idle_challenge : U64 -> Challenge
idle_challenge = |banked| {
    active: Bool.False,
    status: "idle",
    round: 1,
    score: 0,
    banked: banked,
    goal: challenge_goal(1),
    lives: 3,
    strikes: 0,
    streak: 0,
    q_idx: 0,
    hint_shown: Bool.False,
    hint_text: "",
}

fresh_challenge : U64, U64 -> Challenge
fresh_challenge = |round, banked| {
    active: Bool.True,
    status: "playing",
    round: round,
    score: 0,
    banked: banked,
    goal: challenge_goal(round),
    lives: 3,
    strikes: 0,
    streak: 0,
    q_idx: if round > 1 { (round - 1) * 3 } else { 0 },
    hint_shown: Bool.False,
    hint_text: "",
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
            hint: "Hint: it merges three feeds (Recent, Recommendations, Live Activity) and is region 3.",
        }
    } else if q == 1 {
        {
            prompt: "You want the daily quote banner. Which region?",
            answer: "qotd",
            hint: "Hint: the banner shows the quote of the day and is region 5.",
        }
    } else if q == 2 {
        {
            prompt: "You want the file Explorer beside the D5 polar radial graph. Which region?",
            answer: "explore_graph",
            hint: "Hint: it is the center primary pane, region 1.",
        }
    } else if q == 3 {
        {
            prompt: "You want the global all-id interactive stream. Which region?",
            answer: "stream",
            hint: "Hint: chat, phpbb, tweet and app_result entries flow there; region 2.",
        }
    } else if q == 4 {
        {
            prompt: "You want open app tabs and background sessions. Which region?",
            answer: "apps",
            hint: "Hint: its label mentions BG and it holds the embed pane; region 4.",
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
    "Challenge round=${U64.to_str(ch.round)} goal=${U64.to_str(ch.goal)} score=${U64.to_str(ch.score)} banked=${U64.to_str(ch.banked)} lives=${U64.to_str(ch.lives)} streak=${U64.to_str(ch.streak)} status=${ch.status}"
}

challenge_prompt_line : Challenge -> Str
challenge_prompt_line = |ch| {
    if ch.status == "playing" {
        q = challenge_question(ch.q_idx)
        "Scenario: ${q.prompt} Answer with: answer <region-or-setting>"
    } else if ch.status == "won" {
        "Challenge won! Type next for a harder round (score banks), or quit to go back."
    } else if ch.status == "lost" {
        "Challenge lost (3 strikes). Type next for a harder round (score banks), or quit to go back."
    } else {
        "Type challenge: pick the correct region or setting for each scenario. Hint costs 5 points."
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
        with_challenge(model, ch, "CHALLENGE ${challenge_status_line(ch)} ${challenge_prompt_line(ch)}")
    } else {
        banked = if ch.status == "won" or ch.status == "lost" { ch.banked + ch.score } else { ch.banked }
        fresh = fresh_challenge(1, banked)
        with_challenge(model, fresh, "CHALLENGE started ${challenge_status_line(fresh)} ${challenge_prompt_line(fresh)}")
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
            }
            verdict = if won { "CHALLENGE WON" } else { "CORRECT" }
            with_challenge(model, next_ch, "${verdict} +${U64.to_str(points)} ${challenge_status_line(next_ch)} ${challenge_prompt_line(next_ch)}")
        } else {
            new_strikes = ch.strikes + 1
            lost = new_strikes >= 3
            next_ch : Challenge
            next_ch = {
                active: Bool.True,
                status: if lost { "lost" } else { "playing" },
                round: ch.round,
                score: ch.score,
                banked: ch.banked,
                goal: ch.goal,
                lives: if lost { 0 } else { 3 - new_strikes },
                strikes: new_strikes,
                streak: 0,
                q_idx: ch.q_idx + 1,
                hint_shown: Bool.False,
                hint_text: "",
            }
            verdict = if lost { "CHALLENGE LOST" } else { "WRONG" }
            with_challenge(model, next_ch, "${verdict} strike=${U64.to_str(new_strikes)} correct answer was ${q.answer}. ${challenge_status_line(next_ch)} ${challenge_prompt_line(next_ch)}")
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
    } else {
        q = challenge_question(ch.q_idx)
        next_ch : Challenge
        next_ch = {
            active: ch.active,
            status: ch.status,
            round: ch.round,
            score: if ch.score >= 5 { ch.score - 5 } else { 0 },
            banked: ch.banked,
            goal: ch.goal,
            lives: ch.lives,
            strikes: ch.strikes,
            streak: ch.streak,
            q_idx: ch.q_idx,
            hint_shown: Bool.True,
            hint_text: q.hint,
        }
        with_challenge(model, next_ch, "HINT (-5 points) ${q.hint} ${challenge_status_line(next_ch)} ${challenge_prompt_line(next_ch)}")
    }
}

next_challenge : Model -> Model
next_challenge = |model| {
    ch = model.challenge
    if ch.status == "won" or ch.status == "lost" {
        fresh = fresh_challenge(ch.round + 1, ch.banked + ch.score)
        with_challenge(model, fresh, "CHALLENGE next round banked=${U64.to_str(fresh.banked)} ${challenge_status_line(fresh)} ${challenge_prompt_line(fresh)}")
    } else {
        with_challenge(model, ch, "CHALLENGE next is available after a win or loss. ${challenge_status_line(ch)} ${challenge_prompt_line(ch)}")
    }
}

quit_challenge : Model -> Model
quit_challenge = |model| {
    ch = model.challenge
    idle : Challenge
    idle = {
        active: Bool.False,
        status: "idle",
        round: ch.round,
        score: 0,
        banked: ch.banked,
        goal: ch.goal,
        lives: 3,
        strikes: 0,
        streak: 0,
        q_idx: ch.q_idx,
        hint_shown: Bool.False,
        hint_text: "",
    }
    with_challenge(model, idle, "CHALLENGE quit; back to workspace. PAGE: ${page_name(model.active_page)} banked=${U64.to_str(ch.banked)} restarts=${U64.to_str(model.restarts)}")
}

apply_breakpoint : Model, Str -> Model
apply_breakpoint = |model, raw_bp| {
    norm = normalize_bp(raw_bp)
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

# --- Views (Zero-ESC Semantic JSON v1 & Line-Sanitized Stdio) ---

view : Model -> Str
view = |model| layout(model, 1440, 900)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    eff_w = if width == 0 { 1440.U32 } else { width.to_u32_wrap() }
    eff_h = if height == 0 { 900.U32 } else { height.to_u32_wrap() }
    bp = if width > 0 and width != 1440 {
        if eff_w >= 200.U32 { Layout.breakpoint_px(eff_w) } else { Layout.breakpoint_cols(eff_w) }
    } else {
        parse_bp(model.breakpoint)
    }
    preset_name = if model.active_page == 999 { "single" } else { "id_default_home" }
    root_tree = default_home_tree(preset_name)
    solved = Layout.solve(root_tree, { x: 0.U32, y: 0.U32, width: eff_w, height: eff_h })
    slot_summary = U64.to_str(List.len(solved))
    cur_page_name = page_name(model.active_page)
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
                    "PAGE: ${cur_page_name} bp=${bp_to_str(bp)} slots=${slot_summary} Background (${bg_count_str}) restarts=${restarts_str} purity=pure",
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
                    Ui.text(Line.sanitize(if model.challenge.hint_text == "" { "Hint costs 5 points." } else { model.challenge.hint_text })),
                    Ui.text("[Challenge] [Hint] [Next]"),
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
        "[2:Stream] entries=${U64.to_str(List.len(model.stream_entries))} (chat/phpbb/tweet/app_result)",
        "[3:Discover] Recent + Recommendations + Live Activity",
        "[4:Apps/BG] Background (${bg_count_str}) mode=embed restarts=${restarts_str}",
        Line.sanitize(challenge_status_line(model.challenge)),
        Line.sanitize(challenge_prompt_line(model.challenge)),
        "[Challenge] [Hint] [Next]",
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
        ]),
    "{}")
}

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
                next_session_num = RocJson.get_digits_u64_or(obj, "next_session_num", 19, base.next_session_num)
                qotd = RocJson.get_string_or(obj, "qotd", base.qotd)
                entries_dec = decode_str_list(obj, "stream_entries")
                stream_entries = if List.is_empty(entries_dec) { base.stream_entries } else { entries_dec }
                steps = RocJson.get_digits_u64_or(obj, "steps", 19, 0)
                last_msg = RocJson.get_string_or(obj, "last_msg", base.last_msg)
                ch_round_raw = RocJson.get_digits_u64_or(obj, "challenge_round", 19, base.challenge.round)
                ch_round = if ch_round_raw == 0 { 1 } else { ch_round_raw }
                ch_goal_raw = RocJson.get_digits_u64_or(obj, "challenge_goal", 19, 0)
                ch_status_raw = RocJson.get_string_or(obj, "challenge_status", "idle")
                ch_status = if ch_status_raw == "playing" or ch_status_raw == "won" or ch_status_raw == "lost" { ch_status_raw } else { "idle" }
                ch_strikes_raw = RocJson.get_digits_u64_or(obj, "challenge_strikes", 19, 0)
                challenge : Challenge
                challenge = {
                    active: RocJson.get_bool_or(obj, "challenge_active", Bool.False),
                    status: ch_status,
                    round: ch_round,
                    score: RocJson.get_digits_u64_or(obj, "challenge_score", 19, 0),
                    banked: RocJson.get_digits_u64_or(obj, "challenge_banked", 19, 0),
                    goal: if ch_goal_raw == 0 { challenge_goal(ch_round) } else { ch_goal_raw },
                    lives: RocJson.get_digits_u64_or(obj, "challenge_lives", 19, 3),
                    strikes: if ch_strikes_raw > 3 { 3 } else { ch_strikes_raw },
                    streak: RocJson.get_digits_u64_or(obj, "challenge_streak", 19, 0),
                    q_idx: RocJson.get_digits_u64_or(obj, "challenge_q_idx", 19, 0),
                    hint_shown: RocJson.get_bool_or(obj, "challenge_hint_shown", Bool.False),
                    hint_text: RocJson.get_string_or(obj, "challenge_hint_text", ""),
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
    and Str.contains(v, "[Challenge] [Hint] [Next]")
    and Str.contains(stdio_view(m4), "[Challenge] [Hint] [Next]")
    and Str.contains(records(m4), "\"score\":36")
    and !(Line.has_escape(v))
}

expect {
    # Challenge lose: one correct (10), then 3 strikes; next banks and hardens.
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
    and m6.challenge.banked == 10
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
    m2.challenge.score == 10
    and m3.challenge.score == 5
    and Str.contains(m3.challenge.hint_text, "quote of the day")
    and Str.contains(view(m3), "score=5")
    and m4.challenge.score == 5
    and m5.challenge.status == "idle"
    and !(m5.challenge.active)
    and Str.contains(m6.last_msg, "BYE")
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
    and Str.contains(view(m), "[Challenge] [Hint] [Next]")
}
