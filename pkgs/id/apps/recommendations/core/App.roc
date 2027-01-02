import primitives.Primitives
import transclude.Transclude
import lib.Ui
import lib.Line
import lib.RocJson
import lib.RocText

## Recommendations — Provenance-tracked recommendation envelopes and merged
## sidebar feed with strict read-authority filtering, opt-out control, and
## search-history privacy isolation.
##
## Features:
## - Merged sidebar feed containing `recent`, `recommendations` (`reco_edges`
##   provenance envelopes), and `activity`.
## - Strictly monotonic versioned provenance envelopes (`family: "recommendation"`,
##   `class: "recommendation"`, RFC 3339 `captured_at`, monotonic `version`,
##   `inputs_ref`, `source_kind` in `"cooccur"|"similar_user"`, and
##   `payload: { reason, score }`).
## - Strict read-authority filter: private `obj-private-secret` is readable
##   ONLY by `["alice"]`. Viewer `alice` sees it in both `envelopes` and
##   `sidebar.recommendations`; `bob` / `outsider` NEVER see it anywhere.
## - Opt-out (`opt_out on|off`): excludes all `similar_user` recommendations
##   while retaining public `cooccur` recommendations.
## - Search-history privacy isolation: `retention_policies["search-history"].query_text_enabled`
##   defaults strictly to `false`; `search <query>` records anonymized event
##   count ONLY without storing raw query text.
## - Challenge game (`challenge`): seed-rotated escalating rounds predicting
##   the top recommendation for a reader profile. Correct answers score
##   points and build a streak, wrong candidate answers add a strike
##   (3 strikes lose), reaching the goal wins with a grade, `hint` buys a
##   real clue (never free; cost rises per round), `next` banks the score
##   into a harder round after a win/lose, `restart` starts a fresh rotated
##   run preserving viewer/opt-out/feed setup, and `quit` leaves the
##   challenge (or says BYE outside it, as before). Both views carry a
##   state-aware `Buttons:` row of verbatim commands (including one
##   `answer <object_id>` per candidate), so the game is button-only
##   playable. Non-candidate answers are rejected without a strike or
##   revealing the top pick.

Envelope : {
    object_id : Str,
    captured_at : Str,
    version : U64,
    inputs_ref : Str,
    source_kind : Str,
    readable_by : List(Str),
    reason : Str,
    score : Str,
}

FeedItem : {
    object_id : Str,
    title : Str,
    timestamp : Str,
    readable_by : List(Str),
}

Model : {
    viewer : Str,
    opt_out : Bool,
    envelopes : List(Envelope),
    next_version : U64,
    query_text_enabled : Bool,
    search_event_count : U64,
    steps : U64,
    last_msg : Str,
    challenge_active : Bool,
    challenge_phase : Str,
    challenge_round : U64,
    challenge_score : U64,
    challenge_banked : U64,
    challenge_goal : U64,
    challenge_strikes : U64,
    challenge_streak : U64,
    challenge_index : U64,
    challenge_hint : Str,
    challenge_hint_used : Bool,
    challenge_seed : U64,
    challenge_hints : U64,
}

Puzzle : {
    profile : Str,
    candidates : Str,
    choices : List(Str),
    answer : Str,
    hint : Str,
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
    stdio_program = {
        init: init,
        update: |m, line| update(m, 1, line),
        view: stdio_view,
    }
}

seed_envelopes : List(Envelope)
seed_envelopes = [
    {
        object_id: "obj-systems-guide",
        captured_at: "2026-11-30T12:00:00Z",
        version: 1,
        inputs_ref: "graph:cooccur:edge-1",
        source_kind: "cooccur",
        readable_by: [],
        reason: "Co-referenced with core graph architecture",
        score: "0.94",
    },
    {
        object_id: "obj-roc-patterns",
        captured_at: "2026-11-30T12:01:00Z",
        version: 2,
        inputs_ref: "graph:similar-user:cohort-k7",
        source_kind: "similar_user",
        readable_by: [],
        reason: "Frequently read by k>=5 similar readers",
        score: "0.88",
    },
    {
        object_id: "obj-private-secret",
        captured_at: "2026-11-30T12:02:00Z",
        version: 3,
        inputs_ref: "acl:alice-vault:edge-3",
        source_kind: "cooccur",
        readable_by: ["alice"],
        reason: "Linked from alice private vault notes",
        score: "0.97",
    },
    {
        object_id: "obj-protocol-spec",
        captured_at: "2026-11-30T12:03:00Z",
        version: 4,
        inputs_ref: "graph:cooccur:edge-4",
        source_kind: "cooccur",
        readable_by: [],
        reason: "Co-visited with transport protocol RFCs",
        score: "0.85",
    },
]

seed_recent : List(FeedItem)
seed_recent = [
    {
        object_id: "obj-systems-guide",
        title: "Systems Architecture Guide",
        timestamp: "2026-11-30T11:45:00Z",
        readable_by: [],
    },
    {
        object_id: "obj-protocol-spec",
        title: "Multi-Platform Protocol Spec",
        timestamp: "2026-11-30T11:50:00Z",
        readable_by: [],
    },
    {
        object_id: "obj-private-secret",
        title: "Alice Private Design Notes",
        timestamp: "2026-11-30T11:55:00Z",
        readable_by: ["alice"],
    },
]

seed_activity : List(FeedItem)
seed_activity = [
    {
        object_id: "obj-roc-patterns",
        title: "Updated deterministic Roc patterns",
        timestamp: "2026-11-30T11:58:00Z",
        readable_by: [],
    },
    {
        object_id: "obj-systems-guide",
        title: "Added provenance envelope schema",
        timestamp: "2026-11-30T11:59:00Z",
        readable_by: [],
    },
]

init : U64 -> Model
init = |seed| {
    viewer: "bob",
    opt_out: Bool.False,
    envelopes: seed_envelopes,
    next_version: 5,
    query_text_enabled: Bool.False,
    search_event_count: 0,
    steps: 0,
    last_msg: "READY recommendations viewer=bob opt_out=false query_text_enabled=false",
    challenge_active: Bool.False,
    challenge_phase: "idle",
    challenge_round: 1,
    challenge_score: 0,
    challenge_banked: 0,
    challenge_goal: 30,
    challenge_strikes: 0,
    challenge_streak: 0,
    challenge_index: 0,
    challenge_hint: "",
    challenge_hint_used: Bool.False,
    # Seed only rotates the puzzle order (0..8); seed 0 keeps the legacy
    # opening puzzle, so legacy snapshots/expects are unchanged.
    challenge_seed: seed % 9,
    challenge_hints: 0,
}

wants : Model -> Str
wants = |_model| "{}"

# --- Command Dispatch ------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    cmd = Line.parse_line(raw_ev)
    match cmd.command {
        "" => model
        "viewer" => handle_viewer(model, cmd)
        "opt_out" => handle_opt_out(model, cmd)
        "search" => handle_search(model, cmd)
        "add_rec" => handle_add_rec(model, cmd)
        "feed" => handle_feed(model, cmd)
        "policy" => handle_policy(model, cmd)
        "challenge" => handle_challenge(model, cmd)
        "answer" => handle_answer(model, cmd)
        "hint" => handle_hint(model, cmd)
        "next" => handle_next(model, cmd)
        "restart" => handle_restart(model, cmd)
        "help" => {
            ..model,
            steps: model.steps + 1,
            last_msg: "COMMANDS: viewer <name> | opt_out <on|off> | search <query> | add_rec <object_id> <reason> | feed | policy | challenge | answer <object_id> | hint | next | restart | quit",
        }
        "quit" => handle_quit(model, cmd)
        _ => {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: unknown_command ${cmd.command} type help for commands",
        }
    }
}

handle_viewer : Model, Line.Command -> Model
handle_viewer = |model, cmd| {
    name = match Line.arg(cmd, 0) {
        Ok(n) => lowercase_ascii(Line.format_line(n))
        Err(_) => ""
    }
    if name == "" {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: missing_viewer",
        }
    } else {
        next_m = { ..model, viewer: name, steps: model.steps + 1, last_msg: "" }
        vis = visible_envelopes(next_m)
        {
            ..next_m,
            last_msg: "VIEWER=${name} visible=${U64.to_str(List.len(vis))} opt_out=${bool_str(next_m.opt_out)}",
        }
    }
}

handle_opt_out : Model, Line.Command -> Model
handle_opt_out = |model, cmd| {
    raw = match Line.arg(cmd, 0) {
        Ok(v) => lowercase_ascii(Line.format_line(v))
        Err(_) => ""
    }
    if raw == "on" or raw == "true" or raw == "1" {
        next_m = { ..model, opt_out: Bool.True, steps: model.steps + 1, last_msg: "" }
        vis = visible_envelopes(next_m)
        {
            ..next_m,
            last_msg: "OPT_OUT=on visible=${U64.to_str(List.len(vis))}",
        }
    } else if raw == "off" or raw == "false" or raw == "0" {
        next_m = { ..model, opt_out: Bool.False, steps: model.steps + 1, last_msg: "" }
        vis = visible_envelopes(next_m)
        {
            ..next_m,
            last_msg: "OPT_OUT=off visible=${U64.to_str(List.len(vis))}",
        }
    } else {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: invalid_opt_out_value",
        }
    }
}

handle_search : Model, Line.Command -> Model
handle_search = |model, cmd| {
    query = Line.format_line(RocText.split_first_word(cmd.raw).rest)
    if query == "" {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: empty_search_query",
        }
    } else {
        # Privacy isolation: NEVER retain raw query text when query_text_enabled is false.
        next_count = model.search_event_count + 1
        {
            ..model,
            search_event_count: next_count,
            steps: model.steps + 1,
            last_msg: "SEARCH_RECORDED anonymized_event_count=${U64.to_str(next_count)} query_text_enabled=${bool_str(model.query_text_enabled)}",
        }
    }
}

handle_add_rec : Model, Line.Command -> Model
handle_add_rec = |model, cmd| {
    rest = RocText.split_first_word(cmd.raw).rest
    split = RocText.split_first_word(rest)
    obj_id = Line.format_line(split.first)
    reason = Line.format_line(split.rest)
    if obj_id == "" or reason == "" {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: missing_add_rec_args",
        }
    } else {
        src_kind = match Line.param(cmd, "source") {
            Ok(s) =>
                if lowercase_ascii(s) == "similar_user" {
                    "similar_user"
                } else {
                    "cooccur"
                }
            Err(_) => "cooccur"
        }
        v = model.next_version
        env = {
            object_id: obj_id,
            captured_at: "2026-11-30T12:10:00Z",
            version: v,
            inputs_ref: "graph:${src_kind}:edge-${U64.to_str(v)}",
            source_kind: src_kind,
            readable_by: [],
            reason: reason,
            score: "0.82",
        }
        next_envs = append_env_capped(model.envelopes, env, 32)
        {
            ..model,
            envelopes: next_envs,
            next_version: v + 1,
            steps: model.steps + 1,
            last_msg: "ADDED_REC object_id=${obj_id} version=${U64.to_str(v)} source=${src_kind}",
        }
    }
}

handle_feed : Model, Line.Command -> Model
handle_feed = |model, cmd| {
    if has_extra_arg(cmd) {
        extra_arg_error(model, "feed")
    } else {
        vis_recs = visible_envelopes(model)
        vis_recent = visible_feed_items(seed_recent, model.viewer)
        vis_act = visible_feed_items(seed_activity, model.viewer)
        rec_ids = Str.join_with(List.map(vis_recs, |e| e.object_id), ",")
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "FEED viewer=${model.viewer} opt_out=${bool_str(model.opt_out)} recent=${U64.to_str(List.len(vis_recent))} recommendations=${U64.to_str(List.len(vis_recs))} activity=${U64.to_str(List.len(vis_act))} ids=[${rec_ids}]",
        }
    }
}

handle_policy : Model, Line.Command -> Model
handle_policy = |model, cmd| {
    if has_extra_arg(cmd) {
        extra_arg_error(model, "policy")
    } else {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "POLICY search-history.query_text_enabled=${bool_str(model.query_text_enabled)} anonymized_event_count=${U64.to_str(model.search_event_count)}",
        }
    }
}

# No-argument commands reject trailing junk instead of silently ignoring it.
has_extra_arg : Line.Command -> Bool
has_extra_arg = |cmd| match Line.arg(cmd, 0) {
    Ok(_) => Bool.True
    Err(_) => Bool.False
}

extra_arg_error : Model, Str -> Model
extra_arg_error = |model, name| {
    {
        ..model,
        steps: model.steps + 1,
        last_msg: "ERROR: unexpected_argument usage: ${name} (no arguments; nothing changed)",
    }
}

# --- Challenge Game: Predict the Top Recommendation ------------------------
#
# Seed-rotated puzzles: a reader profile plus candidate recommendations
# with their ranking signals; the player answers with the object_id that
# should rank first (`answer <object_id>`, the `obj-` prefix is optional).
# Correct: 10 points + 2 per current streak, streak grows. Wrong candidate:
# a strike and the streak resets; 3 strikes lose. A non-candidate answer
# is rejected with the choice list -- no strike, no advance, and no reveal
# of the top pick, so garbage input is neither punished nor an oracle.
# Reaching the goal wins. `hint` costs 5 points in round 1, +5 per later
# round, once per puzzle, and is refused (not free) when unaffordable.
# `next` after a win/lose banks the score and starts a harder round: a
# larger goal increment and extra distractor candidates (never duplicating
# a candidate already on the board). `restart` starts a fresh round 1 with
# the puzzle order rotated, preserving viewer/opt-out/envelopes/searches.
# `quit` leaves the challenge back to the feed (rotating the next run's
# order); outside a challenge it still says BYE. Puzzles only ever name
# public objects, never ACL-restricted ones, and describe a hypothetical
# reader profile, so the viewer's own opt-out does not change the answer.

challenge_lives : Model -> U64
challenge_lives = |model| if model.challenge_strikes >= 3 { 0 } else { 3 - model.challenge_strikes }

hint_cost : Model -> U64
hint_cost = |model| 5 + (if model.challenge_round == 0 { 0 } else { model.challenge_round - 1 }) * 5

# Every grade is reachable: S = flawless win, A = win with a hint,
# B/C = win after 1/2 strikes, D = loss at >= half the goal, F = other loss.
challenge_grade : Model -> Str
challenge_grade = |model|
    if model.challenge_phase == "won" {
        if model.challenge_strikes == 0 and model.challenge_hints == 0 {
            "S"
        } else if model.challenge_strikes == 0 {
            "A"
        } else if model.challenge_strikes == 1 {
            "B"
        } else {
            "C"
        }
    } else if model.challenge_phase == "lost" {
        if model.challenge_score * 2 >= model.challenge_goal { "D" } else { "F" }
    } else {
        "-"
    }

challenge_status : Model -> Str
challenge_status = |model|
    "CHALLENGE phase=${model.challenge_phase} round=${U64.to_str(model.challenge_round)} score=${U64.to_str(model.challenge_score)} banked=${U64.to_str(model.challenge_banked)} goal=${U64.to_str(model.challenge_goal)} lives=${U64.to_str(challenge_lives(model))} strikes=${U64.to_str(model.challenge_strikes)} streak=${U64.to_str(model.challenge_streak)} hints=${U64.to_str(model.challenge_hints)} grade=${challenge_grade(model)}"

# Candidates on the board this round, including escalating distractors
# that are not already candidates for this puzzle.
current_choices : Model -> List(Str)
current_choices = |model| {
    base = current_puzzle(model).choices
    with_ui =
        if model.challenge_round >= 2 and !List.any(base, |c| c == "obj-ui-design") {
            List.append(base, "obj-ui-design")
        } else {
            base
        }
    if model.challenge_round >= 3 and !List.any(with_ui, |c| c == "obj-data-pipelines") {
        List.append(with_ui, "obj-data-pipelines")
    } else {
        with_ui
    }
}

challenge_prompt : Model -> Str
challenge_prompt = |model| {
    puzzle = current_puzzle(model)
    distractors =
        if model.challenge_round >= 3 and !List.any(puzzle.choices, |c| c == "obj-data-pipelines") {
            "; obj-data-pipelines (weak: stale co-visit)"
        } else {
            ""
        }
    ui_distractor =
        if model.challenge_round >= 2 and !List.any(puzzle.choices, |c| c == "obj-ui-design") {
            "; obj-ui-design (weak: single passing mention)"
        } else {
            ""
        }
    hint_line = if model.challenge_hint == "" { "" } else { " hint: ${model.challenge_hint}" }
    "PREDICT TOP RECOMMENDATION profile: ${puzzle.profile} candidates: ${puzzle.candidates}${ui_distractor}${distractors}${hint_line} answer with: answer <object_id>"
}

# Verbatim, state-aware commands: every bracketed entry can be sent
# exactly as written by a button deck, text box, or terminal, and only
# commands that are valid (and, for hint, affordable/unused) right now
# are offered. Answer buttons make the whole game button-only playable.
button_commands : Model -> List(Str)
button_commands = |model|
    if model.challenge_active and model.challenge_phase == "playing" {
        answers = List.map(current_choices(model), |c| "answer ${c}")
        hint_part =
            if model.challenge_hint_used or model.challenge_score < hint_cost(model) {
                []
            } else {
                ["hint"]
            }
        List.concat(answers, List.concat(hint_part, ["restart", "quit"]))
    } else if model.challenge_active {
        ["next", "restart", "quit"]
    } else {
        opt_cmd = if model.opt_out { "opt_out off" } else { "opt_out on" }
        ["challenge", "viewer alice", "viewer bob", opt_cmd, "feed", "policy"]
    }

button_row : Model -> Str
button_row = |model|
    "Buttons: ${Str.join_with(List.map(button_commands(model), |c| "[${c}]"), " ")}"

start_challenge : Model, Str -> Model
start_challenge = |model, verb| {
    started = {
        ..model,
        challenge_active: Bool.True,
        challenge_phase: "playing",
        challenge_round: 1,
        challenge_score: 0,
        challenge_banked: 0,
        challenge_goal: 30,
        challenge_strikes: 0,
        challenge_streak: 0,
        # Seed-rotated opening puzzle; viewer/opt-out/envelopes/search
        # state in `model` is preserved untouched.
        challenge_index: model.challenge_seed,
        challenge_hint: "",
        challenge_hint_used: Bool.False,
        challenge_hints: 0,
        steps: model.steps + 1,
        last_msg: "",
    }
    {
        ..started,
        last_msg: "${verb} ${challenge_status(started)} viewer=${started.viewer} opt_out=${bool_str(started.opt_out)} preserved",
    }
}

handle_challenge : Model, Line.Command -> Model
handle_challenge = |model, cmd| {
    if has_extra_arg(cmd) {
        extra_arg_error(model, "challenge")
    } else if model.challenge_active and model.challenge_phase == "playing" {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "CHALLENGE_RESUMED ${challenge_status(model)}",
        }
    } else if model.challenge_active {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "CHALLENGE_${model.challenge_phase} grade=${challenge_grade(model)} use next for a harder round, restart for a fresh run, or quit to leave ${challenge_status(model)}",
        }
    } else {
        start_challenge(model, "CHALLENGE_START")
    }
}

handle_restart : Model, Line.Command -> Model
handle_restart = |model, cmd| {
    if has_extra_arg(cmd) {
        extra_arg_error(model, "restart")
    } else if !model.challenge_active {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: no_challenge_to_restart type challenge to start",
        }
    } else {
        # Rotate the order so a restart is not the same memorised run;
        # score/strikes reset, feed setup is preserved by start_challenge.
        rotated = { ..model, challenge_seed: (model.challenge_seed + 1) % 9 }
        start_challenge(rotated, "CHALLENGE_RESTART fresh run, puzzle order rotated;")
    }
}

handle_answer : Model, Line.Command -> Model
handle_answer = |model, cmd| {
    guess = match Line.arg(cmd, 0) {
        Ok(v) => lowercase_ascii(Line.format_line(v))
        Err(_) => ""
    }
    has_second = match Line.arg(cmd, 1) {
        Ok(_) => Bool.True
        Err(_) => Bool.False
    }
    if !model.challenge_active or model.challenge_phase != "playing" {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: no_challenge_in_progress type challenge to start",
        }
    } else if guess == "" {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: missing_answer usage: answer <object_id> choices: ${Str.join_with(current_choices(model), ", ")}",
        }
    } else if has_second {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: unexpected_argument usage: answer <object_id> (one candidate; nothing changed)",
        }
    } else if !List.any(current_choices(model), |c| guess == c or "obj-${guess}" == c) {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: invalid_answer guess=${guess} not a candidate; choose one of: ${Str.join_with(current_choices(model), ", ")} (no strike, puzzle unchanged)",
        }
    } else {
        puzzle = current_puzzle(model)
        if guess == puzzle.answer or "obj-${guess}" == puzzle.answer {
            points = 10 + model.challenge_streak * 2
            score = model.challenge_score + points
            won = score >= model.challenge_goal
            next_m = {
                ..model,
                challenge_score: score,
                challenge_streak: model.challenge_streak + 1,
                challenge_index: model.challenge_index + 1,
                challenge_hint: "",
                challenge_hint_used: Bool.False,
                challenge_phase: if won { "won" } else { "playing" },
                steps: model.steps + 1,
                last_msg: "",
            }
            verdict = if won { "CHALLENGE_WIN" } else { "CORRECT" }
            suffix = if won { " grade=${challenge_grade(next_m)} type next for a harder round, restart for a fresh run, or quit to leave" } else { "" }
            {
                ..next_m,
                last_msg: "${verdict} answer=${puzzle.answer} points=+${U64.to_str(points)} ${challenge_status(next_m)}${suffix}",
            }
        } else {
            strikes = model.challenge_strikes + 1
            lost = strikes >= 3
            next_m = {
                ..model,
                challenge_strikes: strikes,
                challenge_streak: 0,
                challenge_index: model.challenge_index + 1,
                challenge_hint: "",
                challenge_hint_used: Bool.False,
                challenge_phase: if lost { "lost" } else { "playing" },
                steps: model.steps + 1,
                last_msg: "",
            }
            verdict = if lost { "CHALLENGE_LOSE" } else { "WRONG" }
            suffix = if lost { " grade=${challenge_grade(next_m)} type next for a harder round, restart for a fresh run, or quit to leave" } else { "" }
            {
                ..next_m,
                last_msg: "${verdict} guess=${guess} top_was=${puzzle.answer} ${challenge_status(next_m)}${suffix}",
            }
        }
    }
}

handle_hint : Model, Line.Command -> Model
handle_hint = |model, cmd| {
    cost = hint_cost(model)
    if has_extra_arg(cmd) {
        extra_arg_error(model, "hint")
    } else if !model.challenge_active or model.challenge_phase != "playing" {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: no_challenge_in_progress type challenge to start",
        }
    } else if model.challenge_hint_used {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "HINT (already bought, no charge) ${model.challenge_hint} ${challenge_status(model)}",
        }
    } else if model.challenge_score < cost {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: hint_costs_${U64.to_str(cost)}_points score=${U64.to_str(model.challenge_score)} earn points first (no charge, no hint) ${challenge_status(model)}",
        }
    } else {
        puzzle = current_puzzle(model)
        next_m = {
            ..model,
            challenge_score: model.challenge_score - cost,
            challenge_hint: puzzle.hint,
            challenge_hint_used: Bool.True,
            challenge_hints: model.challenge_hints + 1,
            steps: model.steps + 1,
            last_msg: "",
        }
        {
            ..next_m,
            last_msg: "HINT cost=${U64.to_str(cost)} ${puzzle.hint} ${challenge_status(next_m)}",
        }
    }
}

handle_next : Model, Line.Command -> Model
handle_next = |model, cmd| {
    if has_extra_arg(cmd) {
        extra_arg_error(model, "next")
    } else if !model.challenge_active or (model.challenge_phase != "won" and model.challenge_phase != "lost") {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: next_requires_win_or_lose ${challenge_status(model)}",
        }
    } else {
        round = model.challenge_round + 1
        # Bank the score; the harder round demands a larger increment
        # (round 2: +50, round 3: +70, ...) and adds distractor candidates.
        goal = model.challenge_score + 30 + (round - 1) * 20
        next_m = {
            ..model,
            challenge_phase: "playing",
            challenge_round: round,
            challenge_banked: model.challenge_score,
            challenge_goal: goal,
            challenge_strikes: 0,
            challenge_streak: 0,
            challenge_hint: "",
            challenge_hint_used: Bool.False,
            challenge_hints: 0,
            steps: model.steps + 1,
            last_msg: "",
        }
        {
            ..next_m,
            last_msg: "CHALLENGE_NEXT banked=${U64.to_str(next_m.challenge_banked)} hint_cost=${U64.to_str(hint_cost(next_m))} ${challenge_status(next_m)}",
        }
    }
}

handle_quit : Model, Line.Command -> Model
handle_quit = |model, cmd| {
    if has_extra_arg(cmd) {
        extra_arg_error(model, "quit")
    } else if model.challenge_active {
        next_m = {
            ..model,
            challenge_active: Bool.False,
            challenge_phase: "idle",
            challenge_hint: "",
            challenge_hint_used: Bool.False,
            # Next run opens on a rotated puzzle, not the memorised one.
            challenge_seed: (model.challenge_seed + 1) % 9,
            steps: model.steps + 1,
            last_msg: "",
        }
        {
            ..next_m,
            last_msg: "CHALLENGE_QUIT back to feed, puzzle order rotates for the next run ${challenge_status(next_m)}",
        }
    } else {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "BYE recommendations",
        }
    }
}

mod9 : U64 -> U64
mod9 = |n| n % 9

current_puzzle : Model -> Puzzle
current_puzzle = |model| {
    round = if model.challenge_round == 0 { 1 } else { model.challenge_round }
    puzzle_at(mod9(model.challenge_index + (round - 1) * 3))
}

puzzle_at : U64 -> Puzzle
puzzle_at = |n| match n {
    0 => {
        profile: "saved graph architecture and transport RFCs",
        candidates: "obj-systems-guide (co-referenced with both saved topics); obj-roc-patterns (similar readers); obj-protocol-spec (co-visited with RFCs only)",
        choices: ["obj-systems-guide", "obj-roc-patterns", "obj-protocol-spec"],
        answer: "obj-systems-guide",
        hint: "A cooccur edge to two saved topics outweighs similar-user and single co-visit signals.",
    }
    1 => {
        profile: "follows deterministic Roc patterns and testing",
        candidates: "obj-testing-guide (matches testing only); obj-roc-patterns (read by similar readers, matches both interests); obj-systems-guide (general background)",
        choices: ["obj-testing-guide", "obj-roc-patterns", "obj-systems-guide"],
        answer: "obj-roc-patterns",
        hint: "The similar_user envelope whose reason covers both stated interests ranks first.",
    }
    2 => {
        profile: "saved transport protocol RFCs and wire formats",
        candidates: "obj-protocol-spec (co-visited with both RFCs and wire formats); obj-systems-guide (co-referenced once); obj-roc-patterns (similar readers)",
        choices: ["obj-protocol-spec", "obj-systems-guide", "obj-roc-patterns"],
        answer: "obj-protocol-spec",
        hint: "Two cooccur edges to saved material beat one co-reference and a cohort signal.",
    }
    3 => {
        profile: "building search ranking with opt-out controls",
        candidates: "obj-privacy-design (matches opt-out only); obj-search-ranking (co-referenced with ranking and opt-out work); obj-data-pipelines (stale co-visit)",
        choices: ["obj-privacy-design", "obj-search-ranking", "obj-data-pipelines"],
        answer: "obj-search-ranking",
        hint: "The candidate tied to both halves of the profile outranks the single-topic match.",
    }
    4 => {
        profile: "saved Nix modules and reproducible builds",
        candidates: "obj-roc-patterns (similar readers); obj-nix-modules (co-referenced with modules and reproducible builds); obj-testing-guide (matches neither directly)",
        choices: ["obj-roc-patterns", "obj-nix-modules", "obj-testing-guide"],
        answer: "obj-nix-modules",
        hint: "Co-reference with both saved topics is the strongest signal on the board.",
    }
    5 => {
        profile: "auditing provenance envelopes and version history",
        candidates: "obj-data-pipelines (co-visited once); obj-provenance-audit (co-referenced with envelopes and version history); obj-search-ranking (similar readers)",
        choices: ["obj-data-pipelines", "obj-provenance-audit", "obj-search-ranking"],
        answer: "obj-provenance-audit",
        hint: "The envelope whose inputs cover provenance and versioning together ranks first.",
    }
    6 => {
        profile: "designing a merged sidebar feed and its layout",
        candidates: "obj-graph-theory (general background); obj-ui-design (co-referenced with sidebar feeds and layout); obj-privacy-design (matches neither directly)",
        choices: ["obj-graph-theory", "obj-ui-design", "obj-privacy-design"],
        answer: "obj-ui-design",
        hint: "A double cooccur match to the feed and its layout beats general background reading.",
    }
    7 => {
        profile: "writing deterministic tests and expect assertions",
        candidates: "obj-roc-patterns (matches Roc only); obj-testing-guide (co-referenced with deterministic tests and expects); obj-nix-modules (stale co-visit)",
        choices: ["obj-roc-patterns", "obj-testing-guide", "obj-nix-modules"],
        answer: "obj-testing-guide",
        hint: "The candidate matching both testing interests outranks the single-interest match.",
    }
    _ => {
        profile: "studying co-occurrence graphs and ranking edges",
        candidates: "obj-systems-guide (co-referenced once); obj-graph-theory (co-referenced with co-occurrence graphs and ranking edges); obj-protocol-spec (similar readers)",
        choices: ["obj-systems-guide", "obj-graph-theory", "obj-protocol-spec"],
        answer: "obj-graph-theory",
        hint: "Two cooccur edges into the profile beat a single co-reference.",
    }
}

# --- Read-Authority & Opt-Out Filtering ------------------------------------

can_read_acl : List(Str), Str -> Bool
can_read_acl = |acl, viewer| {
    if List.is_empty(acl) {
        Bool.True
    } else {
        List.any(acl, |allowed| allowed == viewer)
    }
}

visible_envelopes : Model -> List(Envelope)
visible_envelopes = |model| {
    List.keep_if(model.envelopes, |env| {
        auth_ok = can_read_acl(env.readable_by, model.viewer)
        opt_ok = if model.opt_out { env.source_kind != "similar_user" } else { Bool.True }
        auth_ok and opt_ok
    })
}

visible_feed_items : List(FeedItem), Str -> List(FeedItem)
visible_feed_items = |items, viewer| {
    List.keep_if(items, |item| can_read_acl(item.readable_by, viewer))
}

append_env_capped : List(Envelope), Envelope, U64 -> List(Envelope)
append_env_capped = |xs, item, cap| {
    appended = List.append(xs, item)
    len = List.len(appended)
    if len > cap {
        List.sublist(appended, { start: len - cap, len: cap })
    } else {
        appended
    }
}

# --- Semantic JSON v1 View / Layout ----------------------------------------

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    w_str = U64.to_str(if width == 0 { 80 } else { width })
    h_str = U64.to_str(if height == 0 { 24 } else { height })
    vis_recs = visible_envelopes(model)
    vis_recent = visible_feed_items(seed_recent, model.viewer)
    vis_act = visible_feed_items(seed_activity, model.viewer)

    rec_items = if List.is_empty(vis_recs) {
        [Ui.item_text("(no recommendations visible)")]
    } else {
        List.map(vis_recs, |e| {
            Ui.item_text("v${U64.to_str(e.version)} ${e.object_id} [${e.source_kind}] (${e.score}) — ${e.reason}")
        })
    }

    recent_items = List.map(vis_recent, |it| Ui.item_text("${it.object_id}: ${it.title}"))
    act_items = List.map(vis_act, |it| Ui.item_text("${it.object_id}: ${it.title}"))

    policy_banner = Ui.alert(
        "info",
        "search-history query_text_enabled=${bool_str(model.query_text_enabled)} | anonymized_events=${U64.to_str(model.search_event_count)} | opt_out=${bool_str(model.opt_out)}",
    )

    sidebar_node = Ui.sidebar("Merged Feed (${model.viewer})", [
        Ui.section("Recent", [Ui.list("unordered", recent_items)]),
        Ui.section("Recommendations (reco_edges)", [Ui.list("ordered", rec_items)]),
        Ui.section("Activity", [Ui.list("unordered", act_items)]),
    ])

    status_bar = Ui.status_bar_text(
        "recommendations",
        "viewer=${model.viewer} opt_out=${bool_str(model.opt_out)} envelopes=${U64.to_str(List.len(vis_recs))} query_text_enabled=${bool_str(model.query_text_enabled)} vp=${w_str}x${h_str}",
    )

    challenge_line = if model.challenge_active and model.challenge_phase == "playing" {
        challenge_prompt(model)
    } else if model.challenge_active {
        "Challenge ${model.challenge_phase} grade=${challenge_grade(model)}: type next for a harder round (score banks), restart for a fresh run, or quit to leave."
    } else {
        "Challenge: predict the top recommendation for a reader profile. Type challenge to play."
    }

    root = Ui.document([
        Ui.page("Recommendations", [
            Ui.heading(1, "Recommendations & Merged Sidebar Feed"),
            policy_banner,
            Ui.text(model.last_msg),
            Ui.text(challenge_status(model)),
            Ui.text(challenge_line),
            Ui.text(button_row(model)),
            sidebar_node,
            status_bar,
        ]),
    ])

    actions =
        if model.challenge_active and model.challenge_phase == "playing" {
            answers = List.map(current_choices(model), |c| Ui.action("answer_${c}", "answer ${c}", "answer ${c}"))
            hint_part =
                if model.challenge_hint_used or model.challenge_score < hint_cost(model) {
                    []
                } else {
                    [Ui.action("hint", "hint", "hint")]
                }
            List.concat(answers, List.concat(hint_part, [
                Ui.action("restart", "restart", "restart"),
                Ui.action("quit", "quit", "quit"),
            ]))
        } else if model.challenge_active {
            [
                Ui.action("next", "next", "next"),
                Ui.action("restart", "restart", "restart"),
                Ui.action("quit", "quit", "quit"),
            ]
        } else {
            opt_action =
                if model.opt_out {
                    Ui.action("opt_out_off", "opt_out off", "opt_out off")
                } else {
                    Ui.action("opt_out_on", "opt_out on", "opt_out on")
                }
            [
                Ui.action("challenge", "challenge", "challenge"),
                Ui.action("viewer_alice", "viewer alice", "viewer alice"),
                Ui.action("viewer_bob", "viewer bob", "viewer bob"),
                opt_action,
                Ui.action("feed", "feed", "feed"),
                Ui.action("policy", "policy", "policy"),
            ]
        }
    doc = Ui.doc("Recommendations", root, actions)
    Ui.render_json(doc)
}

# --- Escape-Free Stdio View ------------------------------------------------

stdio_view : Model -> Str
stdio_view = |model| {
    vis_recs = visible_envelopes(model)
    vis_recent = visible_feed_items(seed_recent, model.viewer)
    vis_act = visible_feed_items(seed_activity, model.viewer)
    rec_summary = Str.join_with(
        List.map(vis_recs, |e| "${e.object_id}@v${U64.to_str(e.version)}(${e.source_kind})"),
        ", ",
    )
    header = "RECOMMENDATIONS viewer=${model.viewer} opt_out=${bool_str(model.opt_out)} query_text_enabled=${bool_str(model.query_text_enabled)} searches=${U64.to_str(model.search_event_count)}"
    feed_line = "SIDEBAR recent=${U64.to_str(List.len(vis_recent))} recommendations=${U64.to_str(List.len(vis_recs))} activity=${U64.to_str(List.len(vis_act))} items=[${rec_summary}]"
    challenge_line = if model.challenge_active and model.challenge_phase == "playing" {
        challenge_prompt(model)
    } else if model.challenge_active {
        "Challenge ${model.challenge_phase} grade=${challenge_grade(model)}: type next for a harder round (score banks), restart for a fresh run, or quit to leave."
    } else {
        "Challenge: predict the top recommendation for a reader profile. Type challenge to play."
    }
    Line.format_lines([header, feed_line, challenge_status(model), challenge_line, button_row(model), model.last_msg])
}

# --- Records, Snapshot, Restore --------------------------------------------

encode_envelope_json : Envelope -> RocJson
encode_envelope_json = |e| {
    RocJson.Object([
        { key: "object_id", value: RocJson.String(e.object_id) },
        { key: "family", value: RocJson.String("recommendation") },
        { key: "class", value: RocJson.String("recommendation") },
        { key: "captured_at", value: RocJson.String(e.captured_at) },
        { key: "version", value: RocJson.Number(U64.to_str(e.version)) },
        { key: "inputs_ref", value: RocJson.String(e.inputs_ref) },
        { key: "source_kind", value: RocJson.String(e.source_kind) },
        {
            key: "payload",
            value: RocJson.Object([
                { key: "reason", value: RocJson.String(e.reason) },
                { key: "score", value: RocJson.Number(e.score) },
            ]),
        },
    ])
}

encode_feed_item_json : FeedItem -> RocJson
encode_feed_item_json = |it| {
    RocJson.Object([
        { key: "object_id", value: RocJson.String(it.object_id) },
        { key: "title", value: RocJson.String(it.title) },
        { key: "timestamp", value: RocJson.String(it.timestamp) },
    ])
}

records : Model -> Str
records = |model| {
    vis_recs = visible_envelopes(model)
    vis_recent = visible_feed_items(seed_recent, model.viewer)
    vis_act = visible_feed_items(seed_activity, model.viewer)
    envs_j = List.map(vis_recs, encode_envelope_json)
    recent_j = List.map(vis_recent, encode_feed_item_json)
    act_j = List.map(vis_act, encode_feed_item_json)
    RocJson.encode_or(
        RocJson.Object([
            { key: "app_id", value: RocJson.String("recommendations") },
            { key: "ok", value: RocJson.Bool(Bool.True) },
            { key: "viewer", value: RocJson.String(model.viewer) },
            { key: "opt_out", value: RocJson.Bool(model.opt_out) },
            { key: "envelopes", value: RocJson.Array(envs_j) },
            { key: "transclude_refs", value: RocJson.Array(List.map(rec_transclude_refs(vis_recs), |s| RocJson.String(s))) },
            {
                key: "sidebar",
                value: RocJson.Object([
                    { key: "recent", value: RocJson.Array(recent_j) },
                    { key: "recommendations", value: RocJson.Array(envs_j) },
                    { key: "activity", value: RocJson.Array(act_j) },
                ]),
            },
            {
                key: "retention_policies",
                value: RocJson.Object([
                    {
                        key: "search-history",
                        value: RocJson.Object([
                            { key: "query_text_enabled", value: RocJson.Bool(model.query_text_enabled) },
                            { key: "anonymized_event_count", value: RocJson.Number(U64.to_str(model.search_event_count)) },
                        ]),
                    },
                ]),
            },
            {
                key: "challenge",
                value: RocJson.Object([
                    { key: "active", value: RocJson.Bool(model.challenge_active) },
                    { key: "phase", value: RocJson.String(model.challenge_phase) },
                    { key: "round", value: RocJson.Number(U64.to_str(model.challenge_round)) },
                    { key: "score", value: RocJson.Number(U64.to_str(model.challenge_score)) },
                    { key: "banked", value: RocJson.Number(U64.to_str(model.challenge_banked)) },
                    { key: "goal", value: RocJson.Number(U64.to_str(model.challenge_goal)) },
                    { key: "lives", value: RocJson.Number(U64.to_str(challenge_lives(model))) },
                    { key: "strikes", value: RocJson.Number(U64.to_str(model.challenge_strikes)) },
                    { key: "streak", value: RocJson.Number(U64.to_str(model.challenge_streak)) },
                    { key: "index", value: RocJson.Number(U64.to_str(model.challenge_index)) },
                    { key: "hints", value: RocJson.Number(U64.to_str(model.challenge_hints)) },
                    { key: "grade", value: RocJson.String(challenge_grade(model)) },
                ]),
            },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
            { key: "last_msg", value: RocJson.String(model.last_msg) },
        ]),
    "{}")
}

snapshot : Model -> Str
snapshot = |model| {
    envs_j = List.map(model.envelopes, |e| {
        RocJson.Object([
            { key: "object_id", value: RocJson.String(e.object_id) },
            { key: "captured_at", value: RocJson.String(e.captured_at) },
            { key: "version", value: RocJson.Number(U64.to_str(e.version)) },
            { key: "inputs_ref", value: RocJson.String(e.inputs_ref) },
            { key: "source_kind", value: RocJson.String(e.source_kind) },
            { key: "readable_by", value: RocJson.from_strings(e.readable_by) },
            { key: "reason", value: RocJson.String(e.reason) },
            { key: "score", value: RocJson.String(e.score) },
        ])
    })
    RocJson.encode_or(
        RocJson.Object([
            { key: "v", value: RocJson.String("RECO1") },
            { key: "viewer", value: RocJson.String(model.viewer) },
            { key: "opt_out", value: RocJson.Bool(model.opt_out) },
            { key: "envelopes", value: RocJson.Array(envs_j) },
            { key: "next_version", value: RocJson.Number(U64.to_str(model.next_version)) },
            { key: "query_text_enabled", value: RocJson.Bool(model.query_text_enabled) },
            { key: "search_event_count", value: RocJson.Number(U64.to_str(model.search_event_count)) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
            { key: "last_msg", value: RocJson.String(model.last_msg) },
            { key: "challenge_active", value: RocJson.Bool(model.challenge_active) },
            { key: "challenge_phase", value: RocJson.String(model.challenge_phase) },
            { key: "challenge_round", value: RocJson.Number(U64.to_str(model.challenge_round)) },
            { key: "challenge_score", value: RocJson.Number(U64.to_str(model.challenge_score)) },
            { key: "challenge_banked", value: RocJson.Number(U64.to_str(model.challenge_banked)) },
            { key: "challenge_goal", value: RocJson.Number(U64.to_str(model.challenge_goal)) },
            { key: "challenge_strikes", value: RocJson.Number(U64.to_str(model.challenge_strikes)) },
            { key: "challenge_streak", value: RocJson.Number(U64.to_str(model.challenge_streak)) },
            { key: "challenge_index", value: RocJson.Number(U64.to_str(model.challenge_index)) },
            { key: "challenge_hint", value: RocJson.String(model.challenge_hint) },
            { key: "challenge_hint_used", value: RocJson.Bool(model.challenge_hint_used) },
            { key: "challenge_seed", value: RocJson.Number(U64.to_str(model.challenge_seed)) },
            { key: "challenge_hints", value: RocJson.Number(U64.to_str(model.challenge_hints)) },
        ]),
    "{}")
}

clamp_u64 : U64, U64 -> U64
clamp_u64 = |v, cap| if v > cap { cap } else { v }

restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if RocJson.get_string_or(obj, "v", "") != "RECO1" {
            init(0)
        } else {
            viewer = RocJson.get_string_or(obj, "viewer", "bob")
            decoded_envs = decode_envelopes(obj)
            # A forged snapshot cannot grow the feed past the in-app cap.
            restored_envs =
                if List.len(decoded_envs) > 32 {
                    List.sublist(decoded_envs, { start: List.len(decoded_envs) - 32, len: 32 })
                } else {
                    decoded_envs
                }
            max_v = List.fold(restored_envs, 0, |best, e| if e.version > best { e.version } else { best })
            nv_raw = clamp_u64(json_u64_or(obj, "next_version", max_v + 1), 1000000)
            next_version = if nv_raw <= max_v { max_v + 1 } else { nv_raw }
            # Challenge fields are additive: legacy RECO1 snapshots without
            # them restore to an idle challenge at round 1 / goal 30, seed 0.
            # Present-but-forged values are clamped and made coherent, so a
            # snapshot cannot mint a win/loss, overflow score/goal maths, or
            # smuggle hint text: phase is re-derived from strikes/score/goal
            # (3 strikes = lost, score >= goal = won, otherwise playing;
            # inactive = idle), and a bought hint is re-derived from the
            # current puzzle instead of trusting the stored string.
            active = RocJson.get_bool_or(obj, "challenge_active", Bool.False)
            round_raw = json_u64_or(obj, "challenge_round", 1)
            challenge_round = if round_raw == 0 { 1 } else { clamp_u64(round_raw, 20) }
            goal_raw = json_u64_or(obj, "challenge_goal", 30)
            challenge_goal = if goal_raw == 0 { 30 } else { clamp_u64(goal_raw, 100000) }
            challenge_score = clamp_u64(json_u64_or(obj, "challenge_score", 0), 100000)
            challenge_strikes = clamp_u64(json_u64_or(obj, "challenge_strikes", 0), 3)
            challenge_index = clamp_u64(json_u64_or(obj, "challenge_index", 0), 100000)
            challenge_phase =
                if !active {
                    "idle"
                } else if challenge_strikes >= 3 {
                    "lost"
                } else if challenge_score >= challenge_goal {
                    "won"
                } else {
                    "playing"
                }
            hint_used_raw = RocJson.get_bool_or(obj, "challenge_hint_used", Bool.False)
            challenge_hint_used = hint_used_raw and challenge_phase == "playing"
            challenge_hint =
                if challenge_hint_used {
                    puzzle_at(mod9(challenge_index + (challenge_round - 1) * 3)).hint
                } else {
                    ""
                }
            {
                viewer: if viewer == "" { "bob" } else { viewer },
                opt_out: RocJson.get_bool_or(obj, "opt_out", Bool.False),
                envelopes: restored_envs,
                next_version: next_version,
                # Privacy invariant: the app never enables query text, so a
                # snapshot claiming otherwise is not honoured.
                query_text_enabled: Bool.False,
                search_event_count: clamp_u64(json_u64_or(obj, "search_event_count", 0), 1000000),
                steps: clamp_u64(json_u64_or(obj, "steps", 0), 1000000),
                last_msg: RocJson.get_string_or(obj, "last_msg", "READY recommendations"),
                challenge_active: active,
                challenge_phase: challenge_phase,
                challenge_round: challenge_round,
                challenge_score: challenge_score,
                challenge_banked: clamp_u64(json_u64_or(obj, "challenge_banked", 0), 100000),
                challenge_goal: challenge_goal,
                challenge_strikes: challenge_strikes,
                challenge_streak: clamp_u64(json_u64_or(obj, "challenge_streak", 0), 99),
                challenge_index: challenge_index,
                challenge_hint: challenge_hint,
                challenge_hint_used: challenge_hint_used,
                challenge_seed: json_u64_or(obj, "challenge_seed", 0) % 9,
                challenge_hints: clamp_u64(json_u64_or(obj, "challenge_hints", 0), 99),
            }
        }
}

decode_envelopes : RocJson -> List(Envelope)
decode_envelopes = |obj| match RocJson.get(obj, "envelopes") {
    Ok(v) => match RocJson.as_array(v) {
        Ok(items) => List.fold(items, [], |acc, it| {
            oid = RocJson.get_string_or(it, "object_id", "")
            if oid == "" {
                acc
            } else {
                sk = RocJson.get_string_or(it, "source_kind", "cooccur")
                norm_sk = if sk == "similar_user" { "similar_user" } else { "cooccur" }
                List.append(acc, {
                    object_id: oid,
                    captured_at: RocJson.get_string_or(it, "captured_at", "2026-11-30T12:00:00Z"),
                    version: json_u64_or(it, "version", 1),
                    inputs_ref: RocJson.get_string_or(it, "inputs_ref", "graph:cooccur:restored"),
                    source_kind: norm_sk,
                    readable_by: json_str_list_or(it, "readable_by"),
                    reason: RocJson.get_string_or(it, "reason", "Restored recommendation"),
                    score: RocJson.get_string_or(it, "score", "0.80"),
                })
            }
        })
        Err(_) => seed_envelopes
    }
    Err(_) => seed_envelopes
}

# --- Wasm32-Safe Helpers ---------------------------------------------------

bool_str : Bool -> Str
bool_str = |b| if b { "true" } else { "false" }

json_u64_or : RocJson, Str, U64 -> U64
json_u64_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(s) => parse_u64_or(s, fallback)
        Err(_) => fallback
    }
    Err(_) => fallback
}

json_str_list_or : RocJson, Str -> List(Str)
json_str_list_or = |obj, key| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_array(v) {
        Ok(items) => List.fold(items, [], |acc, it| match RocJson.as_string(it) {
            Ok(s) => List.append(acc, s)
            Err(_) => acc
        })
        Err(_) => []
    }
    Err(_) => []
}

parse_u64_or : Str, U64 -> U64
parse_u64_or = |s, fallback| {
    bytes = trim_spaces_bytes(Str.to_utf8(s))
    len = List.len(bytes)
    if len == 0 {
        fallback
    } else {
        parse_digits(bytes, 0, len, 0, fallback)
    }
}

parse_digits : List(U8), U64, U64, U64, U64 -> U64
parse_digits = |bytes, idx, len, acc, fallback| {
    if idx >= len {
        acc
    } else {
        b = RocText.byte_at(bytes, idx)
        if b >= 48 and b <= 57 {
            digit = (b - 48).to_u64()
            if acc > 1000000000000000000 {
                fallback
            } else {
                parse_digits(bytes, idx + 1, len, acc * 10 + digit, fallback)
            }
        } else {
            fallback
        }
    }
}

skip_spaces : List(U8), U64, U64 -> U64
skip_spaces = |bytes, idx, len|
    if idx >= len { len } else if RocText.byte_at(bytes, idx) == 32 { skip_spaces(bytes, idx + 1, len) } else { idx }

trim_spaces_bytes : List(U8) -> List(U8)
trim_spaces_bytes = |bytes| {
    len = List.len(bytes)
    start = skip_spaces(bytes, 0, len)
    end = trim_end_idx(bytes, len)
    if start >= end { [] } else { List.sublist(bytes, { start: start, len: end - start }) }
}

trim_end_idx : List(U8), U64 -> U64
trim_end_idx = |bytes, end|
    if end == 0 { 0 } else if RocText.byte_at(bytes, end - 1) == 32 { trim_end_idx(bytes, end - 1) } else { end }

lowercase_ascii : Str -> Str
lowercase_ascii = |s| RocText.text_of(lowercase_ascii_bytes(Str.to_utf8(s)))

lowercase_ascii_bytes : List(U8) -> List(U8)
lowercase_ascii_bytes = |bytes| List.map(bytes, |b| if b >= 65 and b <= 90 { b + 32 } else { b })


# --- Unit Expect Tests -----------------------------------------------------

# 1. Provenance envelopes have strictly monotonic versions and required metadata
expect {
    m0 = init(0)
    m1 = update(m0, 1, "add_rec obj-new-guide Recommended after reading protocols")
    vis = visible_envelopes(m1)
    check = List.fold(vis, { ok: Bool.True, prev: 0 }, |acc, e| {
        { ok: acc.ok and e.version > acc.prev, prev: e.version }
    })
    r = records(m1)
    check.ok
    and List.len(vis) >= 3
    and Str.contains(r, "\"family\":\"recommendation\"")
    and Str.contains(r, "\"class\":\"recommendation\"")
    and Str.contains(r, "\"captured_at\":\"2026-11-30T")
    and Str.contains(r, "\"inputs_ref\":\"graph:")
}

# 2. Read-authority isolation: alice sees obj-private-secret; bob & outsider NEVER do
expect {
    m0 = init(0)
    m_alice = update(m0, 1, "viewer alice")
    m_bob = update(m_alice, 1, "viewer bob")
    m_out = update(m_alice, 1, "viewer outsider")
    alice_rec = records(m_alice)
    bob_rec = records(m_bob)
    out_rec = records(m_out)
    alice_vis = visible_envelopes(m_alice)
    bob_vis = visible_envelopes(m_bob)
    out_vis = visible_envelopes(m_out)
    List.any(alice_vis, |e| e.object_id == "obj-private-secret")
    and Str.contains(alice_rec, "obj-private-secret")
    and !List.any(bob_vis, |e| e.object_id == "obj-private-secret")
    and !Str.contains(bob_rec, "obj-private-secret")
    and !Str.contains(view(m_bob), "obj-private-secret")
    and !Str.contains(stdio_view(m_bob), "obj-private-secret")
    and !List.any(out_vis, |e| e.object_id == "obj-private-secret")
    and !Str.contains(out_rec, "obj-private-secret")
}

# 3. Opt-out excludes all similar_user recommendations while keeping public cooccur
expect {
    m0 = init(0)
    m_on = update(m0, 1, "opt_out on")
    m_off = update(m_on, 1, "opt_out off")
    vis_on = visible_envelopes(m_on)
    vis_off = visible_envelopes(m_off)
    List.any(vis_off, |e| e.source_kind == "similar_user")
    and !List.any(vis_on, |e| e.source_kind == "similar_user")
    and List.any(vis_on, |e| e.source_kind == "cooccur")
}

# 4. Search-history privacy isolation: query_text_enabled == false, raw query not retained
expect {
    m0 = init(0)
    m1 = update(m0, 1, "search ultra-secret-medical-query")
    m2 = update(m1, 1, "policy")
    r = records(m2)
    s = snapshot(m2)
    !m2.query_text_enabled
    and m2.search_event_count == 1
    and Str.contains(r, "\"query_text_enabled\":false")
    and Str.contains(r, "\"anonymized_event_count\":1")
    and !Str.contains(r, "ultra-secret-medical-query")
    and !Str.contains(s, "ultra-secret-medical-query")
    and !Str.contains(stdio_view(m1), "ultra-secret-medical-query")
}

# 5. Merged sidebar contains recent, recommendations, activity + Semantic JSON v1 + empty wants
expect {
    m0 = init(0)
    m1 = update(m0, 1, "feed")
    r = records(m1)
    v = view(m1)
    l = layout(m1, 120, 40)
    sv = stdio_view(m1)
    Str.contains(r, "\"sidebar\":{\"recent\":[")
    and Str.contains(r, "\"recommendations\":[")
    and Str.contains(r, "\"activity\":[")
    and Str.contains(v, "\"kind\":\"semantic\"")
    and Str.contains(l, "\"kind\":\"semantic\"")
    and wants(m1) == "{}"
    and !Line.has_escape(sv)
}

# 6. Snapshot / restore round-trip identity & malformed restore totality
expect {
    m0 = init(0)
    m1 = update(m0, 1, "viewer alice")
    m2 = update(m1, 1, "opt_out on")
    m3 = update(m2, 1, "search private-term")
    m4 = update(m3, 1, "add_rec obj-extra Extra provenance edge")
    s1 = snapshot(m4)
    rt = restore(s1)
    bad = restore("<<<malformed-reco-snapshot>>>")
    snapshot(rt) == s1
    and records(rt) == records(m4)
    and view(rt) == view(m4)
    and snapshot(bad) == snapshot(init(0))
}

# 7. Challenge win: correct answers score + streak, hint costs points for a
# real clue, reaching the goal wins, next banks score into a harder round
expect {
    m0 = init(0)
    m1 = update(m0, 1, "challenge")
    m2 = update(m1, 1, "answer obj-systems-guide")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "answer roc-patterns")
    m5 = update(m4, 1, "answer obj-protocol-spec")
    m6 = update(m5, 1, "next")
    m7 = update(m6, 1, "answer obj-ui-design")
    v = view(m6)
    sv = stdio_view(m6)
    r = records(m7)
    m1.challenge_active
    and m1.challenge_phase == "playing"
    and m1.challenge_goal == 30
    and m2.challenge_score == 10
    and m2.challenge_streak == 1
    and m3.challenge_score == 5
    and Str.contains(m3.last_msg, "HINT cost=5")
    and Str.contains(m3.challenge_hint, "similar_user")
    and m4.challenge_score == 17
    and m5.challenge_phase == "won"
    and m5.challenge_score == 31
    and Str.contains(m5.last_msg, "CHALLENGE_WIN")
    and m6.challenge_round == 2
    and m6.challenge_banked == 31
    and m6.challenge_score == 31
    and m6.challenge_goal == 81
    and m6.challenge_strikes == 0
    and challenge_lives(m6) == 3
    and m7.challenge_score == 41
    and m7.challenge_streak == 1
    and m5.challenge_hints == 1
    and Str.contains(m5.last_msg, "grade=A")
    and Str.contains(v, "Buttons: [answer obj-graph-theory] [answer obj-ui-design] [answer obj-privacy-design] [hint] [restart] [quit]")
    and Str.contains(v, "goal=81")
    and Str.contains(sv, "Buttons: [answer obj-graph-theory] [answer obj-ui-design] [answer obj-privacy-design] [hint] [restart] [quit]")
    and Str.contains(sv, "PREDICT TOP RECOMMENDATION")
    and Str.contains(r, "\"challenge\":{\"active\":true")
    and Str.contains(r, "\"score\":41")
    and snapshot(restore(snapshot(m7))) == snapshot(m7)
}

# 8. Challenge lose: three wrong answers are three strikes, next restarts
# harder with the (zero) score banked, quit returns to the feed then BYE
expect {
    m0 = init(0)
    early = update(m0, 1, "answer obj-systems-guide")
    m1 = update(m0, 1, "challenge")
    m2 = update(m1, 1, "answer obj-roc-patterns")
    m3 = update(m2, 1, "answer obj-testing-guide")
    m4 = update(m3, 1, "answer obj-systems-guide")
    m5 = update(m4, 1, "next")
    m6 = update(m5, 1, "quit")
    m7 = update(m6, 1, "quit")
    Str.contains(early.last_msg, "ERROR: no_challenge_in_progress")
    and m2.challenge_strikes == 1
    and m2.challenge_streak == 0
    and Str.contains(m2.last_msg, "WRONG")
    and m4.challenge_phase == "lost"
    and m4.challenge_strikes == 3
    and challenge_lives(m4) == 0
    and Str.contains(m4.last_msg, "CHALLENGE_LOSE")
    and Str.contains(m4.last_msg, "grade=F")
    and Str.contains(stdio_view(m4), "Buttons: [next] [restart] [quit]")
    and m5.challenge_phase == "playing"
    and m5.challenge_round == 2
    and m5.challenge_banked == 0
    and m5.challenge_goal == 50
    and !m6.challenge_active
    and m6.challenge_phase == "idle"
    and Str.contains(m6.last_msg, "CHALLENGE_QUIT")
    and m7.last_msg == "BYE recommendations"
}

# 9. Legacy RECO1 snapshot (no challenge fields) restores with idle-challenge
# defaults, keeps its original state, and can then start a challenge
expect {
    legacy = "{\"v\":\"RECO1\",\"viewer\":\"alice\",\"opt_out\":true,\"next_version\":5,\"query_text_enabled\":false,\"search_event_count\":2,\"steps\":7,\"last_msg\":\"legacy ready\"}"
    m = restore(legacy)
    started = update(m, 1, "challenge")
    answered = update(started, 1, "answer obj-systems-guide")
    m.viewer == "alice"
    and m.opt_out
    and m.search_event_count == 2
    and m.steps == 7
    and !m.challenge_active
    and m.challenge_phase == "idle"
    and m.challenge_round == 1
    and m.challenge_score == 0
    and m.challenge_goal == 30
    and started.challenge_phase == "playing"
    and answered.challenge_score == 10
    and Str.contains(snapshot(answered), "\"challenge_score\":10")
    and snapshot(restore(snapshot(answered))) == snapshot(answered)
}

# 10. Button-only win to completion, then button restart: every command
# sent is copied verbatim from the state-aware Buttons row shown just
# before it; restart rotates the opening puzzle and preserves feed setup
expect {
    m0 = update(update(init(0), 1, "viewer alice"), 1, "opt_out on")
    idle_row = stdio_view(m0)
    m1 = update(m0, 1, "challenge")
    row1 = stdio_view(m1)
    m2 = update(m1, 1, "answer obj-systems-guide")
    row2 = stdio_view(m2)
    m3 = update(m2, 1, "answer obj-roc-patterns")
    m4 = update(m3, 1, "answer obj-protocol-spec")
    won_row = stdio_view(m4)
    m5 = update(m4, 1, "restart")
    row5 = stdio_view(m5)
    m6 = update(m5, 1, "answer obj-roc-patterns")
    m7 = update(m6, 1, "answer obj-protocol-spec")
    m8 = update(m7, 1, "answer obj-search-ranking")
    Str.contains(idle_row, "Buttons: [challenge] [viewer alice] [viewer bob] [opt_out off] [feed] [policy]")
    and Str.contains(row1, "Buttons: [answer obj-systems-guide] [answer obj-roc-patterns] [answer obj-protocol-spec] [restart] [quit]")
    and Str.contains(row2, "[hint]")
    and m4.challenge_phase == "won"
    and m4.challenge_score == 36
    and Str.contains(m4.last_msg, "CHALLENGE_WIN")
    and Str.contains(m4.last_msg, "grade=S")
    and Str.contains(won_row, "Buttons: [next] [restart] [quit]")
    and Str.contains(m5.last_msg, "CHALLENGE_RESTART")
    and m5.challenge_round == 1
    and m5.challenge_score == 0
    and m5.challenge_strikes == 0
    and m5.viewer == "alice"
    and m5.opt_out
    and Str.contains(row5, "Buttons: [answer obj-testing-guide] [answer obj-roc-patterns] [answer obj-systems-guide] [restart] [quit]")
    and m8.challenge_phase == "won"
    and m8.challenge_score == 36
    and Str.contains(m8.last_msg, "grade=S")
}

# 11. Button-only lose to completion, then next: wrong candidate buttons
# strike out, next banks into round 2 where the hint costs 10 (not 5)
# and the ui-design distractor is not duplicated when it is a candidate
expect {
    m1 = update(init(0), 1, "challenge")
    m2 = update(m1, 1, "answer obj-roc-patterns")
    m3 = update(m2, 1, "answer obj-testing-guide")
    m4 = update(m3, 1, "answer obj-systems-guide")
    lost_row = stdio_view(m4)
    m5 = update(m4, 1, "next")
    row5 = stdio_view(m5)
    broke_hint = update(m5, 1, "hint")
    m6 = update(m5, 1, "answer obj-ui-design")
    m7 = update(m6, 1, "hint")
    m8 = update(m7, 1, "quit")
    m9 = update(m8, 1, "quit")
    m4.challenge_phase == "lost"
    and challenge_lives(m4) == 0
    and Str.contains(m4.last_msg, "grade=F")
    and Str.contains(lost_row, "Buttons: [next] [restart] [quit]")
    and m5.challenge_round == 2
    and m5.challenge_goal == 50
    and Str.contains(row5, "[answer obj-ui-design]")
    and !Str.contains(row5, "obj-ui-design (weak")
    and Str.contains(broke_hint.last_msg, "ERROR: hint_costs_10_points")
    and !broke_hint.challenge_hint_used
    and m6.challenge_score == 10
    and Str.contains(m7.last_msg, "HINT cost=10")
    and m7.challenge_score == 0
    and m7.challenge_hints == 1
    and Str.contains(m8.last_msg, "CHALLENGE_QUIT")
    and m9.last_msg == "BYE recommendations"
}

# 12. No free hint, no oracle from garbage, no silent junk arguments,
# and the init seed really rotates the opening puzzle
expect {
    seeded = update(init(1), 1, "challenge")
    seeded_first = update(seeded, 1, "answer obj-roc-patterns")
    m1 = update(init(0), 1, "challenge")
    free_hint = update(m1, 1, "hint")
    garbage = update(m1, 1, "answer banana")
    non_candidate = update(m1, 1, "answer obj-ui-design")
    extra = update(m1, 1, "answer obj-systems-guide please")
    m2 = update(m1, 1, "answer obj-systems-guide")
    hint_extra = update(m2, 1, "hint please")
    m3 = update(m2, 1, "hint")
    hint_again = update(m3, 1, "hint")
    unknown = update(m3, 1, "frobnicate")
    seeded_first.challenge_score == 10
    and Str.contains(free_hint.last_msg, "ERROR: hint_costs_5_points")
    and free_hint.challenge_score == 0
    and !free_hint.challenge_hint_used
    and Str.contains(garbage.last_msg, "ERROR: invalid_answer")
    and !Str.contains(garbage.last_msg, "top_was")
    and garbage.challenge_strikes == 0
    and garbage.challenge_index == m1.challenge_index
    and Str.contains(non_candidate.last_msg, "ERROR: invalid_answer")
    and non_candidate.challenge_strikes == 0
    and Str.contains(extra.last_msg, "ERROR: unexpected_argument")
    and extra.challenge_score == 0
    and extra.challenge_index == m1.challenge_index
    and Str.contains(hint_extra.last_msg, "ERROR: unexpected_argument")
    and hint_extra.challenge_score == 10
    and !hint_extra.challenge_hint_used
    and m3.challenge_score == 5
    and hint_again.challenge_score == 5
    and Str.contains(hint_again.last_msg, "already bought, no charge")
    and Str.contains(unknown.last_msg, "ERROR: unknown_command frobnicate type help")
}

# 13. Forged snapshots are clamped/coherent: no minted phase, no overflow
# bait, no smuggled hint text, query text stays disabled; restoring the
# sanitised snapshot is then stable
expect {
    forged = "{\"v\":\"RECO1\",\"viewer\":\"bob\",\"opt_out\":false,\"next_version\":5,\"query_text_enabled\":true,\"search_event_count\":0,\"steps\":0,\"last_msg\":\"forged\",\"challenge_active\":true,\"challenge_phase\":\"playing\",\"challenge_round\":999999,\"challenge_score\":999999999,\"challenge_banked\":999999999,\"challenge_goal\":1,\"challenge_strikes\":0,\"challenge_streak\":999999,\"challenge_index\":999999999,\"challenge_hint\":\"FORGED-HINT obj-systems-guide\",\"challenge_hint_used\":true,\"challenge_seed\":999,\"challenge_hints\":999999}"
    m = restore(forged)
    inactive = restore("{\"v\":\"RECO1\",\"challenge_active\":false,\"challenge_phase\":\"playing\",\"challenge_score\":0,\"challenge_goal\":30}")
    fake_lost = restore("{\"v\":\"RECO1\",\"challenge_active\":true,\"challenge_phase\":\"lost\",\"challenge_score\":0,\"challenge_goal\":30,\"challenge_strikes\":0}")
    struck_out = restore("{\"v\":\"RECO1\",\"challenge_active\":true,\"challenge_phase\":\"playing\",\"challenge_score\":0,\"challenge_goal\":30,\"challenge_strikes\":3}")
    m.challenge_phase == "won"
    and m.challenge_round == 20
    and m.challenge_score == 100000
    and m.challenge_banked == 100000
    and m.challenge_streak == 99
    and m.challenge_hints == 99
    and m.challenge_seed == 0
    and m.challenge_hint == ""
    and !m.challenge_hint_used
    and !m.query_text_enabled
    and !Str.contains(view(m), "FORGED-HINT")
    and snapshot(restore(snapshot(m))) == snapshot(m)
    and inactive.challenge_phase == "idle"
    and fake_lost.challenge_phase == "playing"
    and struck_out.challenge_phase == "lost"
}

# --- Shared Primitives & Transclude integration -----------------------------

canonical_item_uri : Str -> Str
canonical_item_uri = |id| Primitives.canonical_uri("recommendations", "rec", id)

expect {
    u = canonical_item_uri("r-1")
    u == "id.recommendations/v1:rec:r-1"
        and Primitives.extract_refs("See [[note:index]]") == ["note:index"]
        and (match Transclude.parse_directives("@ref(target=\"${u}\")") { Ok(d) => List.len(d) == 1, Err(_) => Bool.False })
}

rec_transclude_refs : List(Envelope) -> List(Str)
rec_transclude_refs = |envs|
    List.fold(envs, [], |acc, e| {
        match Transclude.parse_directives(e.object_id) {
            Ok(dirs) => List.concat(acc, List.map(dirs, |d| d.target))
            Err(_) => acc
        }
    })

expect Str.contains(records(init(0)), "\"transclude_refs\":")
