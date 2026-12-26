import lib.Line
import lib.RocJson
import lib.Ui
import layout.Layout

## Jira Issue & Project Tracker.
##
## Features:
## - Kanban columns (`backlog`, `todo`, `in_progress`, `review`, `done`) with
##   strict adjacent-step transition enforcement in world/WASM mode.
## - Multi-blocker hard dependency DAG (`blocks`/`parent`) with transitive cycle
##   rejection (self-loops, 2-node, and N-node cycles) plus soft `relates_to` links.
## - Labels, priorities, sprint filter, immutable audit counter, and role-based
##   edit guards (`viewer` -> `cap_denied`).
## - Composable `id-layout` sidebar + Kanban board adapting to viewport size.
## - Escape-free `roc-stdio` line protocol (`create`, `move`, `link`, `board`, `quit`).
## - Arcade challenge mode (`challenge`/`play`): five deterministic, escalating
##   triage rounds (status transitions, priority, blockers, story points, and a
##   combined release puzzle) with 3 lives, streak scoring, paid hints, grades,
##   and a HUD plus declared `[Challenge] [Hint] [Next] [Help]` button row.

Issue : {
    id : U64,
    key : Str,
    title : Str,
    status : Str,
    priority : Str,
    sprint : Str,
    labels : List(Str),
}

Edge : {
    from : U64,
    to : U64,
}

StrIssue : {
    key : Str,
    status : Str,
}

StrEdge : {
    from : Str,
    kind : Str,
    to : Str,
}

ChallengeQ : {
    prompt : Str,
    options : List(Str),
    answer : U64,
    hint_text : Str,
}

Model : {
    issues : List(Issue),
    dag_edges : List(Edge),
    soft_links : List(Edge),
    audit_count : U64,
    outcome : Str,
    sprint_filter : Str,
    stdio_issues : List(StrIssue),
    stdio_edges : List(StrEdge),
    stdio_reply : Str,
    # Arcade challenge state. Idle defaults (state "idle", round 0) keep
    # records and the snapshot byte-identical to the pre-challenge format.
    ch_state : Str,
    ch_level : U64,
    ch_round : U64,
    ch_score : I64,
    ch_lives : U64,
    ch_streak : U64,
    ch_best : U64,
    ch_hints : U64,
    ch_hint_used : Bool,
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
    issues: [],
    dag_edges: [],
    soft_links: [],
    audit_count: 0,
    outcome: "init",
    sprint_filter: "",
    stdio_issues: [],
    stdio_edges: [],
    stdio_reply: "READY jira",
    ch_state: "idle",
    ch_level: 1,
    ch_round: 0,
    ch_score: 0,
    ch_lives: 3,
    ch_streak: 0,
    ch_best: 0,
    ch_hints: 0,
    ch_hint_used: Bool.False,
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

# --- WASM / World update ---------------------------------------------------

update : Model, U64, Str -> Model
update = |model, pid, ev|
    if pid == 0 {
        model
    } else {
        match RocJson.decode(ev) {
            # A plain-text challenge command (text box / Quake terminal hosts
            # that forward the raw line) drives the same logic as stdio.
            # Anything else undecodable keeps the legacy refusal.
            Err(_) => if is_challenge_text(model, ev) {
                challenge_outcome(stdio_update(model, ev))
            } else {
                { ..model, outcome: "refused" }
            }
            Ok(doc) => apply_json_cmd(model, pid, doc)
        }
    }

apply_json_cmd : Model, U64, RocJson -> Model
apply_json_cmd = |model, pid, doc| {
    kind = RocJson.get_string_or(doc, "kind", "")
    if kind == "Create" {
        id = u64_field(doc, "id")
        if id == 0 {
            { ..model, outcome: "refused" }
        } else if has_issue(model.issues, id) {
            { ..model, outcome: "already-exists" }
        } else {
            title_raw = RocJson.get_string_or(doc, "title", "")
            prio_raw = RocJson.get_string_or(doc, "priority", "")
            sprint = RocJson.get_string_or(doc, "sprint", "")
            labels = List.map(RocJson.get_array_or(doc, "labels", []), as_str_or_empty)
            issue = {
                id: id,
                key: "ISS-${U64.to_str(id)}",
                title: if title_raw == "" { "Issue ${U64.to_str(id)}" } else { title_raw },
                status: "backlog",
                priority: if prio_raw == "" { "medium" } else { prio_raw },
                sprint: sprint,
                labels: labels,
            }
            {
                ..model,
                issues: List.append(model.issues, issue),
                audit_count: model.audit_count + 1,
                outcome: "created",
            }
        }
    } else if kind == "Move" {
        id = u64_field(doc, "id")
        next_st = RocJson.get_string_or(doc, "status", "")
        next_rank = status_rank(next_st)
        if next_rank == 255 {
            { ..model, outcome: "refused-transition" }
        } else {
            match find_issue(model.issues, id) {
                Err(_) => { ..model, outcome: "refused" }
                Ok(iss) => {
                    cur_rank = status_rank(iss.status)
                    adjacent = (next_rank == cur_rank + 1) or (cur_rank == next_rank + 1)
                    if !adjacent {
                        { ..model, outcome: "refused-transition" }
                    } else {
                        next_issues = List.map(model.issues, |i| if i.id == id { { ..i, status: next_st } } else { i })
                        {
                            ..model,
                            issues: next_issues,
                            audit_count: model.audit_count + 1,
                            outcome: "moved",
                        }
                    }
                }
            }
        }
    } else if kind == "Link" {
        from_id = u64_field(doc, "from")
        to_id = u64_field(doc, "to")
        link_type = RocJson.get_string_or(doc, "type", "")
        if from_id == 0 or to_id == 0 {
            { ..model, outcome: "refused" }
        } else if link_type == "relates_to" {
            {
                ..model,
                soft_links: List.append(model.soft_links, { from: from_id, to: to_id }),
                audit_count: model.audit_count + 1,
                outcome: "linked",
            }
        } else if from_id == to_id or can_reach(model.dag_edges, [to_id], [], from_id, List.len(model.dag_edges) + 4) {
            { ..model, outcome: "refused-cycle" }
        } else {
            {
                ..model,
                dag_edges: List.append(model.dag_edges, { from: from_id, to: to_id }),
                audit_count: model.audit_count + 1,
                outcome: "linked",
            }
        }
    } else if kind == "Edit" {
        role = RocJson.get_string_or(doc, "role", "")
        if role == "viewer" or pid == 2 {
            { ..model, outcome: "cap_denied" }
        } else {
            id = u64_field(doc, "id")
            if !has_issue(model.issues, id) {
                { ..model, outcome: "refused" }
            } else {
                new_title = RocJson.get_string_or(doc, "title", "")
                new_prio = RocJson.get_string_or(doc, "priority", "")
                new_sprint = RocJson.get_string_or(doc, "sprint", "")
                next_issues = List.map(model.issues, |i| {
                    if i.id == id {
                        {
                            ..i,
                            title: if new_title == "" { i.title } else { new_title },
                            priority: if new_prio == "" { i.priority } else { new_prio },
                            sprint: if new_sprint == "" { i.sprint } else { new_sprint },
                        }
                    } else {
                        i
                    }
                })
                {
                    ..model,
                    issues: next_issues,
                    audit_count: model.audit_count + 1,
                    outcome: "moved",
                }
            }
        }
    } else if kind == "FilterSprint" {
        { ..model, sprint_filter: RocJson.get_string_or(doc, "sprint", ""), outcome: "filtered" }
    } else if kind == "Challenge" or kind == "Play" {
        challenge_outcome(stdio_update(model, "challenge"))
    } else if kind == "Hint" {
        challenge_outcome(stdio_update(model, "hint"))
    } else if kind == "Next" {
        challenge_outcome(stdio_update(model, "next"))
    } else if kind == "Lab" {
        challenge_outcome(stdio_update(model, "lab"))
    } else if kind == "Quit" and model.ch_state != "idle" {
        challenge_outcome(stdio_update(model, "quit"))
    } else if kind == "Answer" {
        pick = u64_field(doc, "answer")
        pick2 = if pick == 0 { u64_field(doc, "choice") } else { pick }
        challenge_outcome(stdio_update(model, "answer ${U64.to_str(pick2)}"))
    } else if kind == "Command" or kind == "Text" or kind == "Input" {
        raw_text = RocJson.get_string_or(doc, "text", "")
        cmd_text = if raw_text == "" { RocJson.get_string_or(doc, "command", "") } else { raw_text }
        cmd_text2 = if cmd_text == "" { RocJson.get_string_or(doc, "input", "") } else { cmd_text }
        if is_challenge_text(model, cmd_text2) {
            challenge_outcome(stdio_update(model, cmd_text2))
        } else {
            { ..model, outcome: "refused" }
        }
    } else {
        { ..model, outcome: "refused" }
    }
}

# --- Stdio update / view ---------------------------------------------------

stdio_update : Model, Str -> Model
stdio_update = |model, raw_line| {
    cmd = Line.parse_line(raw_line)
    match cmd.command {
        "" => model
        # Idle `quit` keeps the legacy BYE; in a challenge it exits to the lab.
        "quit" => if model.ch_state == "idle" {
            { ..model, stdio_reply: "BYE" }
        } else {
            challenge_exit(model)
        }
        "challenge" => challenge_start(model)
        "play" => challenge_start(model)
        "answer" => challenge_answer_text(model, Line.arg(cmd, 0) ?? "")
        "1" => challenge_bare(model, 1)
        "2" => challenge_bare(model, 2)
        "3" => challenge_bare(model, 3)
        "4" => challenge_bare(model, 4)
        "hint" => challenge_hint(model)
        "next" => challenge_next(model)
        "lab" => if model.ch_state == "idle" {
            { ..model, stdio_reply: "LAB: no challenge running - type challenge/play to start | [Challenge] [Hint] [Next] [Help]" }
        } else {
            challenge_exit(model)
        }
        "create" => {
            key = Line.arg(cmd, 0) ?? ""
            if key == "" {
                { ..model, stdio_reply: "ERR: missing_issue_key" }
            } else if List.any(model.stdio_issues, |i| i.key == key) {
                { ..model, stdio_reply: "ERR: issue_already_exists" }
            } else {
                updated = List.append(model.stdio_issues, { key: key, status: "backlog" })
                { ..model, stdio_issues: updated, audit_count: model.audit_count + 1, stdio_reply: "CREATED ${key} status=backlog" }
            }
        }
        "move" => {
            key = Line.arg(cmd, 0) ?? ""
            st = Line.arg(cmd, 1) ?? ""
            if key == "" or st == "" {
                { ..model, stdio_reply: "ERR: usage move <key> <status>" }
            } else if !List.any(model.stdio_issues, |i| i.key == key) {
                { ..model, stdio_reply: "ERR: issue_not_found" }
            } else if status_rank(st) == 255 {
                { ..model, stdio_reply: "ERR: unknown_status" }
            } else {
                updated = List.map(model.stdio_issues, |i| if i.key == key { { ..i, status: st } } else { i })
                { ..model, stdio_issues: updated, audit_count: model.audit_count + 1, stdio_reply: "MOVED ${key} status=${st}" }
            }
        }
        "link" => {
            a = Line.arg(cmd, 0) ?? ""
            rel = Line.arg(cmd, 1) ?? ""
            b = Line.arg(cmd, 2) ?? ""
            if a == "" or rel == "" or b == "" {
                { ..model, stdio_reply: "ERR: usage link <from> <type> <to>" }
            } else if rel == "blocks" and (a == b or str_can_reach(model.stdio_edges, [b], [], a, List.len(model.stdio_edges) + 4)) {
                { ..model, stdio_reply: "ERR: refused-cycle" }
            } else {
                edge = { from: a, kind: rel, to: b }
                {
                    ..model,
                    stdio_edges: List.append(model.stdio_edges, edge),
                    audit_count: model.audit_count + 1,
                    stdio_reply: "LINKED ${a} ${rel} ${b}",
                }
            }
        }
        "board" => {
            {
                ..model,
                stdio_reply: "BOARD issues=${U64.to_str(List.len(model.stdio_issues))} edges=${U64.to_str(List.len(model.stdio_edges))}",
            }
        }
        "list" => {
            {
                ..model,
                stdio_reply: "BOARD issues=${U64.to_str(List.len(model.stdio_issues))} edges=${U64.to_str(List.len(model.stdio_edges))}",
            }
        }
        # Idle help is byte-identical to the legacy text; challenge help is
        # shown once a challenge is running (the view panel advertises it).
        "help" => if model.ch_state == "idle" {
            {
                ..model,
                stdio_reply: "COMMANDS: create <key> | move <key> <status> | link <from> <type> <to> | board | quit",
            }
        } else {
            {
                ..model,
                stdio_reply: "CHALLENGE COMMANDS: challenge/play | answer <1-4> or bare 1-4 | hint (-30, once per round) | next (harder after a win, retry after a loss) | quit/lab to exit | help | [Challenge] [Hint] [Next] [Help]",
            }
        }
        _ => { ..model, stdio_reply: "ERR: unknown_command" }
    }
}

stdio_view : Model -> Str
stdio_view = |model| Line.format_line(model.stdio_reply)

# --- Arcade challenge mode ---------------------------------------------------
#
# Five deterministic rounds per level, escalating across the tracker's own
# domain: (1) adjacent status transition, (2) priority triage, (3) which
# blocker holds the release, (4) remaining story points, (5) a combined
# blocker + transition + cycle puzzle. Issue ids and story points scale with
# the level, so `next` after a campaign win (level + 1) is a harder variant,
# while `next` after a loss retries the same level. 3 lives for the whole
# campaign: a wrong answer costs a life and retries the same question, a
# correct answer scores 100 + 50*(round-1) + 25*streak + 50*(level-1), and
# a hint costs 30 (once per round; score may go negative). Challenge play
# never touches issues, edges, or the audit count.

is_challenge_text : Model, Str -> Bool
is_challenge_text = |model, text| {
    c = Line.parse_line(text).command
    c == "challenge"
    or c == "play"
    or c == "answer"
    or c == "hint"
    or c == "next"
    or c == "lab"
    or (model.ch_state != "idle" and (c == "1" or c == "2" or c == "3" or c == "4" or c == "quit" or c == "help"))
}

challenge_outcome : Model -> Model
challenge_outcome = |model| { ..model, outcome: "challenge-${model.ch_state}" }

challenge_question : U64, U64 -> ChallengeQ
challenge_question = |lvl_raw, rnd| {
    lvl = if lvl_raw == 0 { 1 } else { lvl_raw }
    extra = lvl - 1
    if rnd == 1.U64 {
        {
            prompt: "ISS-${U64.to_str(100 + lvl)} is in_progress. Which status is the only adjacent forward step?",
            options: ["backlog", "todo", "review", "done"],
            answer: 3,
            hint_text: "Columns run backlog -> todo -> in_progress -> review -> done, one adjacent step at a time.",
        }
    } else if rnd == 2.U64 {
        a = 200 + lvl
        {
            prompt: "Triage first: ISS-${U64.to_str(a)} critical/todo, ISS-${U64.to_str(a + 1)} low/review, ISS-${U64.to_str(a + 2)} medium/backlog, ISS-${U64.to_str(a + 3)} high/done. Which issue do you triage first?",
            options: ["ISS-${U64.to_str(a)}", "ISS-${U64.to_str(a + 1)}", "ISS-${U64.to_str(a + 2)}", "ISS-${U64.to_str(a + 3)}"],
            answer: 1,
            hint_text: "Highest priority among issues that are not done wins; done work needs no triage.",
        }
    } else if rnd == 3.U64 {
        a = 300 + lvl
        {
            prompt: "ISS-${U64.to_str(a)} blocks ISS-${U64.to_str(a + 1)}, ISS-${U64.to_str(a + 1)} blocks ISS-${U64.to_str(a + 2)} (the release). ISS-${U64.to_str(a)} is done, ISS-${U64.to_str(a + 1)} is in_progress, ISS-${U64.to_str(a + 2)} is todo. Which issue blocks the release right now?",
            options: ["ISS-${U64.to_str(a)}", "ISS-${U64.to_str(a + 1)}", "ISS-${U64.to_str(a + 2)}", "nothing blocks it"],
            answer: 2,
            hint_text: "Follow the blocks chain from the release backwards to the first issue that is not done.",
        }
    } else if rnd == 4.U64 {
        p1 = 3 + extra
        p2 = 5 + extra
        p3 = 8 + extra
        p4 = 2 + extra
        remaining = p1 + p3 + p4
        {
            prompt: "A sprint holds issues of ${U64.to_str(p1)}, ${U64.to_str(p2)}, ${U64.to_str(p3)} and ${U64.to_str(p4)} story points. The ${U64.to_str(p2)}-point issue is done. How many points remain?",
            options: [U64.to_str(remaining), U64.to_str(remaining + p2), U64.to_str(remaining - p1), U64.to_str(p3)],
            answer: 1,
            hint_text: "Add every issue except the done one; done points no longer count against the sprint.",
        }
    } else {
        a = 500 + lvl
        {
            prompt: "ISS-${U64.to_str(a)} (critical, review) blocks ISS-${U64.to_str(a + 1)} (high, todo); ISS-${U64.to_str(a + 2)} (low, backlog) relates_to ISS-${U64.to_str(a + 1)}. The release needs ISS-${U64.to_str(a + 1)} done. What is the correct next move?",
            options: [
                "Move ISS-${U64.to_str(a + 1)} todo -> done, skipping steps",
                "Move ISS-${U64.to_str(a)} review -> done to unblock ISS-${U64.to_str(a + 1)}",
                "Move ISS-${U64.to_str(a + 2)} backlog -> done first",
                "Link ISS-${U64.to_str(a + 1)} blocks ISS-${U64.to_str(a)}",
            ],
            answer: 2,
            hint_text: "Clear the hard blocker first with an adjacent step; relates_to never blocks, and the reverse link would form a cycle.",
        }
    }
}

challenge_hud : Model -> Str
challenge_hud = |model| {
    danger = if model.ch_state == "playing" and model.ch_lives == 1.U64 {
        " | DANGER: last life!"
    } else {
        ""
    }
    "Goal: clear 5 triage rounds | Level: ${U64.to_str(model.ch_level)} Round: ${U64.to_str(model.ch_round)}/5 Score: ${I64.to_str(model.ch_score)} Lives: ${U64.to_str(model.ch_lives)} Streak: ${U64.to_str(model.ch_streak)} Best: ${U64.to_str(model.ch_best)} Hints: ${U64.to_str(model.ch_hints)}${danger}"
}

challenge_grade : Model -> Str
challenge_grade = |model|
    if model.ch_state == "won" {
        if model.ch_score >= 1100.I64 { "S" }
        else if model.ch_score >= 900.I64 { "A" }
        else if model.ch_score >= 700.I64 { "B" }
        else if model.ch_score >= 500.I64 { "C" }
        else { "D" }
    } else if model.ch_score >= 600.I64 {
        "C"
    } else if model.ch_score >= 350.I64 {
        "D"
    } else {
        "F"
    }

challenge_option_at : ChallengeQ, U64 -> Str
challenge_option_at = |q, idx| match List.get(q.options, idx) {
    Ok(text) => text
    Err(_) => ""
}

challenge_options_text : ChallengeQ -> Str
challenge_options_text = |q|
    "1) ${challenge_option_at(q, 0)}  2) ${challenge_option_at(q, 1)}  3) ${challenge_option_at(q, 2)}  4) ${challenge_option_at(q, 3)}"

challenge_reply : Model, Str -> Str
challenge_reply = |model, prefix|
    if model.ch_state == "playing" {
        q = challenge_question(model.ch_level, model.ch_round)
        "${prefix} | ${challenge_hud(model)} | Q: ${q.prompt} | ${challenge_options_text(q)} | [Challenge] [Hint] [Next] [Help] | answer <1-4> or bare 1-4, hint -30"
    } else if model.ch_state == "round_won" {
        "${prefix} | ${challenge_hud(model)} | Round ${U64.to_str(model.ch_round)} cleared - type next for round ${U64.to_str(model.ch_round + 1)} (harder) | [Challenge] [Hint] [Next] [Help]"
    } else if model.ch_state == "won" {
        "${prefix} WIN grade=${challenge_grade(model)} | ${challenge_hud(model)} | next = harder level ${U64.to_str(model.ch_level + 1)}, challenge = restart level 1, quit/lab = exit | [Challenge] [Hint] [Next] [Help]"
    } else if model.ch_state == "lost" {
        "${prefix} LOSE grade=${challenge_grade(model)} | ${challenge_hud(model)} | next = retry level ${U64.to_str(model.ch_level)}, challenge = restart level 1, quit/lab = exit | [Challenge] [Hint] [Next] [Help]"
    } else {
        "${prefix} | ${challenge_hud(model)} | Type challenge/play to start | [Challenge] [Hint] [Next] [Help]"
    }

challenge_prompt_text : Model -> Str
challenge_prompt_text = |model|
    if model.ch_state == "playing" {
        "Q: ${challenge_question(model.ch_level, model.ch_round).prompt}"
    } else if model.ch_state == "round_won" {
        "Round ${U64.to_str(model.ch_round)} cleared - press Next or type next for a harder round."
    } else if model.ch_state == "won" {
        "WIN grade=${challenge_grade(model)} - next starts harder level ${U64.to_str(model.ch_level + 1)}."
    } else if model.ch_state == "lost" {
        "LOSE grade=${challenge_grade(model)} - next retries level ${U64.to_str(model.ch_level)}."
    } else {
        "Arcade triage: press Challenge or type challenge/play. Answer 1-4, a hint costs 30, you have 3 lives."
    }

challenge_choices_text : Model -> Str
challenge_choices_text = |model|
    if model.ch_state == "playing" {
        challenge_options_text(challenge_question(model.ch_level, model.ch_round))
    } else {
        "Commands: challenge/play | answer <1-4> or bare 1-4 | hint (-30) | next | quit/lab | help"
    }

challenge_fresh : Model, U64, Str -> Model
challenge_fresh = |model, lvl, prefix| {
    m2 = {
        ..model,
        ch_state: "playing",
        ch_level: lvl,
        ch_round: 1,
        ch_score: 0,
        ch_lives: 3,
        ch_streak: 0,
        ch_best: 0,
        ch_hints: 0,
        ch_hint_used: Bool.False,
    }
    { ..m2, stdio_reply: challenge_reply(m2, prefix) }
}

challenge_start : Model -> Model
challenge_start = |model|
    if model.ch_state == "playing" or model.ch_state == "round_won" {
        { ..model, stdio_reply: challenge_reply(model, "CHALLENGE already running") }
    } else {
        challenge_fresh(model, 1, "CHALLENGE START")
    }

challenge_exit : Model -> Model
challenge_exit = |model| {
    m2 = {
        ..model,
        ch_state: "idle",
        ch_level: 1,
        ch_round: 0,
        ch_score: 0,
        ch_lives: 3,
        ch_streak: 0,
        ch_best: 0,
        ch_hints: 0,
        ch_hint_used: Bool.False,
    }
    {
        ..m2,
        stdio_reply: "CHALLENGE_EXIT final score=${I64.to_str(model.ch_score)} level=${U64.to_str(model.ch_level)} round=${U64.to_str(model.ch_round)}/5 state=${model.ch_state} | back to the tracker lab | [Challenge] [Hint] [Next] [Help]",
    }
}

challenge_bare : Model, U64 -> Model
challenge_bare = |model, pick|
    if model.ch_state == "idle" {
        # Bare digits keep the legacy unknown-command reply when idle.
        { ..model, stdio_reply: "ERR: unknown_command" }
    } else {
        challenge_answer(model, pick)
    }

challenge_answer_text : Model, Str -> Model
challenge_answer_text = |model, text| match U64.from_str(text) {
    Ok(pick) => challenge_answer(model, pick)
    Err(_) => { ..model, stdio_reply: challenge_reply(model, "ERR: usage answer <1-4>") }
}

challenge_answer : Model, U64 -> Model
challenge_answer = |model, pick|
    if model.ch_state != "playing" {
        note = if model.ch_state == "round_won" {
            "ERR: round already cleared - type next"
        } else if model.ch_state == "idle" {
            "ERR: no challenge running - type challenge/play"
        } else {
            "ERR: challenge finished - type next or challenge"
        }
        { ..model, stdio_reply: challenge_reply(model, note) }
    } else if pick < 1.U64 or pick > 4.U64 {
        { ..model, stdio_reply: challenge_reply(model, "ERR: usage answer <1-4>") }
    } else if pick == challenge_question(model.ch_level, model.ch_round).answer {
        pts = 100 + 50 * (model.ch_round - 1) + 25 * model.ch_streak + 50 * (model.ch_level - 1)
        streak2 = model.ch_streak + 1
        m2 = {
            ..model,
            ch_state: if model.ch_round == 5.U64 { "won" } else { "round_won" },
            ch_score: model.ch_score + pts.to_i64_wrap(),
            ch_streak: streak2,
            ch_best: if streak2 > model.ch_best { streak2 } else { model.ch_best },
        }
        { ..m2, stdio_reply: challenge_reply(m2, "CORRECT +${U64.to_str(pts)}") }
    } else {
        lives2 = if model.ch_lives == 0 { 0 } else { model.ch_lives - 1 }
        m2 = {
            ..model,
            ch_state: if lives2 == 0 { "lost" } else { "playing" },
            ch_lives: lives2,
            ch_streak: 0,
        }
        note = if lives2 == 0 { "WRONG -1 life" } else { "WRONG -1 life, try again" }
        { ..m2, stdio_reply: challenge_reply(m2, note) }
    }

challenge_hint : Model -> Model
challenge_hint = |model|
    if model.ch_state != "playing" {
        { ..model, stdio_reply: challenge_reply(model, "ERR: hint needs a running round - type challenge/play or next") }
    } else {
        q = challenge_question(model.ch_level, model.ch_round)
        if model.ch_hint_used {
            { ..model, stdio_reply: challenge_reply(model, "HINT (already paid this round): ${q.hint_text}") }
        } else {
            m2 = {
                ..model,
                ch_score: model.ch_score - 30,
                ch_hints: model.ch_hints + 1,
                ch_hint_used: Bool.True,
            }
            { ..m2, stdio_reply: challenge_reply(m2, "HINT (-30): ${q.hint_text}") }
        }
    }

challenge_next : Model -> Model
challenge_next = |model|
    if model.ch_state == "round_won" {
        m2 = {
            ..model,
            ch_state: "playing",
            ch_round: model.ch_round + 1,
            ch_hint_used: Bool.False,
        }
        { ..m2, stdio_reply: challenge_reply(m2, "NEXT round ${U64.to_str(m2.ch_round)} - harder") }
    } else if model.ch_state == "won" {
        challenge_fresh(model, model.ch_level + 1, "NEXT LEVEL ${U64.to_str(model.ch_level + 1)} - harder")
    } else if model.ch_state == "lost" {
        challenge_fresh(model, model.ch_level, "RETRY level ${U64.to_str(model.ch_level)}")
    } else if model.ch_state == "playing" {
        { ..model, stdio_reply: challenge_reply(model, "ERR: finish this round first - answer <1-4>") }
    } else {
        { ..model, stdio_reply: challenge_reply(model, "ERR: no challenge running - type challenge/play") }
    }

# --- DAG reachability (BFS with visited set & fuel bound) ------------------

can_reach : List(Edge), List(U64), List(U64), U64, U64 -> Bool
can_reach = |edges, frontier, visited, target, fuel|
    if fuel == 0 or List.is_empty(frontier) {
        Bool.False
    } else if List.any(frontier, |n| n == target) {
        Bool.True
    } else {
        next_visited = List.concat(visited, frontier)
        next_frontier = List.fold(frontier, [], |acc, cur| {
            List.fold(edges, acc, |inner, e| {
                if e.from == cur and !List.any(next_visited, |v| v == e.to) and !List.any(inner, |x| x == e.to) {
                    List.append(inner, e.to)
                } else {
                    inner
                }
            })
        })
        can_reach(edges, next_frontier, next_visited, target, fuel - 1)
    }

str_can_reach : List(StrEdge), List(Str), List(Str), Str, U64 -> Bool
str_can_reach = |edges, frontier, visited, target, fuel|
    if fuel == 0 or List.is_empty(frontier) {
        Bool.False
    } else if List.any(frontier, |n| n == target) {
        Bool.True
    } else {
        next_visited = List.concat(visited, frontier)
        next_frontier = List.fold(frontier, [], |acc, cur| {
            List.fold(edges, acc, |inner, e| {
                if e.kind == "blocks" and e.from == cur and !List.any(next_visited, |v| v == e.to) and !List.any(inner, |x| x == e.to) {
                    List.append(inner, e.to)
                } else {
                    inner
                }
            })
        })
        str_can_reach(edges, next_frontier, next_visited, target, fuel - 1)
    }

status_rank : Str -> U8
status_rank = |s| match s {
    "backlog" => 0
    "todo" => 1
    "in_progress" => 2
    "review" => 3
    "done" => 4
    _ => 255
}

has_issue : List(Issue), U64 -> Bool
has_issue = |issues, id| List.any(issues, |i| i.id == id)

find_issue : List(Issue), U64 -> Try(Issue, [NotFound])
find_issue = |issues, id| match List.find_first(issues, |i| i.id == id) {
    Ok(found) => Ok(found)
    Err(_) => Err(NotFound)
}

# --- Composable id-layout & Semantic UI view -------------------------------

board_layout_tree = Layout.preset_side_panel

view : Model -> Str
view = |model| layout(model, 1280, 800)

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
    slots = Layout.collect_slots(board_layout_tree)

    visible_issues = if model.sprint_filter == "" {
        model.issues
    } else {
        List.keep_if(model.issues, |i| i.sprint == model.sprint_filter)
    }

    sidebar_node = Ui.sidebar("Filters", [
        Ui.heading(2, "Sprint"),
        Ui.text(if model.sprint_filter == "" { "All Sprints" } else { model.sprint_filter }),
        Ui.text("Hard DAG edges: ${U64.to_str(List.len(model.dag_edges))}"),
        Ui.text("Soft links: ${U64.to_str(List.len(model.soft_links))}"),
    ])

    header_row = Ui.row([Ui.header_cell("ID"), Ui.header_cell("Title"), Ui.header_cell("Status"), Ui.header_cell("Priority")])
    issue_rows = List.map(visible_issues, |i| Ui.row([
        Ui.data_cell(U64.to_str(i.id)),
        Ui.data_cell(i.title),
        Ui.data_cell(i.status),
        Ui.data_cell(i.priority),
    ]))
    board_panel = Ui.panel("Kanban Board", [
        Ui.table("Issues", List.concat([header_row], issue_rows)),
    ])

    # Arcade challenge HUD: goal/score/round in plain view text, a literal
    # bracket button row for text hosts, and declared semantic buttons so
    # default-controls / text-box / Quake-terminal hosts can all drive it.
    challenge_panel = Ui.panel("Arcade Challenge", [
        Ui.text(challenge_hud(model)),
        Ui.text(challenge_prompt_text(model)),
        Ui.text(challenge_choices_text(model)),
        Ui.text("[Challenge] [Hint] [Next] [Help]"),
        Ui.form("challenge_controls", [
            Ui.button("challenge", "Challenge"),
            Ui.button("hint", "Hint"),
            Ui.button("next", "Next"),
            Ui.button("help", "Help"),
        ]),
    ])

    body = match bp {
        SM => Ui.section("Jira Compact", [board_panel, sidebar_node])
        _ => Ui.split("h", [22, 78], [sidebar_node, board_panel])
    }
    status = Ui.status_bar_text(
        "jira",
        "issues=${U64.to_str(List.len(model.issues))} dag=${U64.to_str(List.len(model.dag_edges))} audit=${U64.to_str(model.audit_count)} outcome=${model.outcome} panes=${U64.to_str(List.len(slots))} bp=${bp_str}",
    )
    doc = Ui.doc(
        "Jira Tracker",
        Ui.document([Ui.page("Jira Tracker", [body, challenge_panel, status])]),
        [
            Ui.action("create", "create_issue", "Create Issue"),
            Ui.action("challenge", "challenge", "Challenge"),
            Ui.action("hint", "hint", "Hint"),
            Ui.action("next", "next", "Next"),
            Ui.action("help", "help", "Help"),
        ],
    )
    Ui.render_json(doc)
}

# --- Records, Wants, Snapshot / Restore ------------------------------------

wants : Model -> Str
wants = |_model| "{\"v\":1,\"subscribe\":[\"issues\"],\"requests\":[]}"

records : Model -> Str
records = |model| {
    issues_j = Str.join_with(List.map(model.issues, encode_issue), ",")
    hard_j = Str.join_with(List.map(model.dag_edges, encode_edge), ",")
    soft_j = Str.join_with(List.map(model.soft_links, encode_edge), ",")
    "{\"issues\":[${issues_j}],\"dag_edges\":[${hard_j}],\"soft_links\":[${soft_j}],\"audit_count\":${U64.to_str(model.audit_count)},\"outcome\":${Line.json_quote(model.outcome)},\"sprint_filter\":${Line.json_quote(model.sprint_filter)}}"
}

encode_issue : Issue -> Str
encode_issue = |i| {
    lbls = Str.join_with(List.map(i.labels, Line.json_quote), ",")
    "{\"id\":${U64.to_str(i.id)},\"key\":${Line.json_quote(i.key)},\"title\":${Line.json_quote(i.title)},\"status\":${Line.json_quote(i.status)},\"priority\":${Line.json_quote(i.priority)},\"sprint\":${Line.json_quote(i.sprint)},\"labels\":[${lbls}]}"
}

encode_edge : Edge -> Str
encode_edge = |e| "[${U64.to_str(e.from)},${U64.to_str(e.to)}]"

snapshot : Model -> Str
snapshot = |model| {
    issues_j = Str.join_with(List.map(model.issues, encode_issue), ",")
    hard_j = Str.join_with(List.map(model.dag_edges, encode_edge), ",")
    soft_j = Str.join_with(List.map(model.soft_links, encode_edge), ",")
    # Additive only: an idle challenge adds nothing, so the idle snapshot is
    # byte-identical to the legacy JIR1 format and old snapshots restore idle.
    challenge_j = if model.ch_state == "idle" {
        ""
    } else {
        ",\"challenge\":{\"state\":${Line.json_quote(model.ch_state)},\"level\":${U64.to_str(model.ch_level)},\"round\":${U64.to_str(model.ch_round)},\"score\":${I64.to_str(model.ch_score)},\"lives\":${U64.to_str(model.ch_lives)},\"streak\":${U64.to_str(model.ch_streak)},\"best\":${U64.to_str(model.ch_best)},\"hints\":${U64.to_str(model.ch_hints)},\"hint_used\":${if model.ch_hint_used { "1" } else { "0" }}}"
    }
    "{\"v\":\"JIR1\",\"issues\":[${issues_j}],\"dag_edges\":[${hard_j}],\"soft_links\":[${soft_j}],\"audit_count\":${U64.to_str(model.audit_count)},\"outcome\":${Line.json_quote(model.outcome)},\"sprint_filter\":${Line.json_quote(model.sprint_filter)}${challenge_j}}"
}

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) =>
        if RocJson.get_string_or(doc, "v", "") != "JIR1" {
            init(0)
        } else {
            issues = List.map(RocJson.get_array_or(doc, "issues", []), |item| {
                id: u64_field(item, "id"),
                key: RocJson.get_string_or(item, "key", ""),
                title: RocJson.get_string_or(item, "title", ""),
                status: RocJson.get_string_or(item, "status", ""),
                priority: RocJson.get_string_or(item, "priority", ""),
                sprint: RocJson.get_string_or(item, "sprint", ""),
                labels: List.map(RocJson.get_array_or(item, "labels", []), as_str_or_empty),
            })
            hard = List.map(RocJson.get_array_or(doc, "dag_edges", []), decode_edge)
            soft = List.map(RocJson.get_array_or(doc, "soft_links", []), decode_edge)
            # Legacy snapshots have no "challenge" field: restore idle.
            ch = RocJson.get_or_null(doc, "challenge")
            ch_state_raw = RocJson.get_string_or(ch, "state", "")
            ch_active = ch_state_raw == "playing" or ch_state_raw == "round_won" or ch_state_raw == "won" or ch_state_raw == "lost"
            ch_round_raw = u64_field(ch, "round")
            ch_lives_raw = u64_field(ch, "lives")
            base = {
                issues: issues,
                dag_edges: hard,
                soft_links: soft,
                audit_count: u64_field(doc, "audit_count"),
                outcome: RocJson.get_string_or(doc, "outcome", ""),
                sprint_filter: RocJson.get_string_or(doc, "sprint_filter", ""),
                stdio_issues: [],
                stdio_edges: [],
                stdio_reply: "READY jira",
                ch_state: if ch_active { ch_state_raw } else { "idle" },
                ch_level: if !ch_active or u64_field(ch, "level") == 0 { 1 } else { u64_field(ch, "level") },
                ch_round: if !ch_active { 0 } else if ch_round_raw == 0 { 1 } else if ch_round_raw > 5.U64 { 5 } else { ch_round_raw },
                ch_score: if ch_active { i64_field(ch, "score") } else { 0 },
                ch_lives: if !ch_active { 3 } else if ch_lives_raw > 3.U64 { 3 } else { ch_lives_raw },
                ch_streak: if ch_active { u64_field(ch, "streak") } else { 0 },
                ch_best: if ch_active { u64_field(ch, "best") } else { 0 },
                ch_hints: if ch_active { u64_field(ch, "hints") } else { 0 },
                ch_hint_used: ch_active and u64_field(ch, "hint_used") == 1.U64,
            }
            if ch_active {
                { ..base, stdio_reply: challenge_reply(base, "RESTORED") }
            } else {
                base
            }
        }
}

decode_edge : RocJson -> Edge
decode_edge = |val| match RocJson.as_array(val) {
    Ok(pair) => {
        from_id = match List.get(pair, 0) {
            Ok(v) => as_u64(v)
            Err(_) => 0
        }
        to_id = match List.get(pair, 1) {
            Ok(v) => as_u64(v)
            Err(_) => 0
        }
        { from: from_id, to: to_id }
    }
    Err(_) => { from: 0, to: 0 }
}

# --- Shared helpers --------------------------------------------------------


as_str_or_empty : RocJson -> Str
as_str_or_empty = |val| match RocJson.as_string(val) {
    Ok(s) => s
    Err(_) => ""
}

as_u64 : RocJson -> U64
as_u64 = |val| match RocJson.as_number(val) {
    Ok(s) => match U64.from_str(s) {
        Ok(n) => n
        Err(_) => 0
    }
    Err(_) => 0
}

u64_field : RocJson, Str -> U64
u64_field = |val, key| as_u64(RocJson.get_or_null(val, key))

i64_field : RocJson, Str -> I64
i64_field = |val, key| match RocJson.as_number(RocJson.get_or_null(val, key)) {
    Ok(s) => match I64.from_str(s) {
        Ok(n) => n
        Err(_) => 0
    }
    Err(_) => 0
}

clamp_u32 : U64, U32 -> U32
clamp_u32 = |n, fallback|
    if n == 0 { fallback } else if n > 65535 { 65535.U32 } else { n.to_u32_wrap() }

# --- Expect tests ----------------------------------------------------------

expect {
    m0 = update(init(1), 1, "{\"kind\":\"Create\",\"id\":1}")
    m1 = update(m0, 1, "{\"kind\":\"Create\",\"id\":2}")
    m2 = update(m1, 1, "{\"kind\":\"Move\",\"id\":1,\"status\":\"todo\"}")
    m3 = update(m2, 1, "{\"kind\":\"Move\",\"id\":1,\"status\":\"in_progress\"}")
    m4 = update(m3, 1, "{\"kind\":\"Move\",\"id\":1,\"status\":\"review\"}")
    m5 = update(m4, 1, "{\"kind\":\"Move\",\"id\":1,\"status\":\"done\"}")
    m6 = update(m5, 1, "{\"kind\":\"Link\",\"from\":1,\"to\":2,\"type\":\"blocks\"}")
    m7 = update(m6, 1, "{\"kind\":\"Link\",\"from\":2,\"to\":1,\"type\":\"relates_to\"}")
    st1 = match find_issue(m7.issues, 1) {
        Ok(i) => i.status
        Err(_) => ""
    }
    st1 == "done" and List.len(m7.dag_edges) == 1 and List.len(m7.soft_links) == 1 and m7.audit_count == 8
}

expect {
    m0 = update(init(1), 1, "{\"kind\":\"Create\",\"id\":1}")
    m1 = update(m0, 1, "{\"kind\":\"Create\",\"id\":2}")
    m2 = update(m1, 1, "{\"kind\":\"Create\",\"id\":3}")
    m3 = update(m2, 1, "{\"kind\":\"Link\",\"from\":1,\"to\":2,\"type\":\"blocks\"}")
    m4 = update(m3, 1, "{\"kind\":\"Link\",\"from\":2,\"to\":3,\"type\":\"blocks\"}")
    c1 = update(m4, 1, "{\"kind\":\"Link\",\"from\":1,\"to\":1,\"type\":\"blocks\"}")
    c2 = update(m4, 1, "{\"kind\":\"Link\",\"from\":2,\"to\":1,\"type\":\"blocks\"}")
    c3 = update(m4, 1, "{\"kind\":\"Link\",\"from\":3,\"to\":1,\"type\":\"blocks\"}")
    bad_mv = update(m4, 1, "{\"kind\":\"Move\",\"id\":1,\"status\":\"done\"}")
    bad_ed = update(m4, 2, "{\"kind\":\"Edit\",\"id\":1,\"role\":\"viewer\"}")
    c1.outcome == "refused-cycle"
    and c2.outcome == "refused-cycle"
    and c3.outcome == "refused-cycle"
    and List.len(c3.dag_edges) == 2
    and bad_mv.outcome == "refused-transition"
    and bad_ed.outcome == "cap_denied"
}

expect {
    s0 = stdio_init(0)
    s1 = stdio_update(s0, "create ISS-1")
    s2 = stdio_update(s1, "move ISS-1 in_progress")
    s3 = stdio_update(s2, "link ISS-1 blocks ISS-2")
    s4 = stdio_update(s3, "board")
    stdio_view(s4) == "BOARD issues=1 edges=1"
}

expect {
    m1 = update(init(1), 1, "{\"kind\":\"Create\",\"id\":1}")
    restored = restore(snapshot(m1))
    List.len(restored.issues) == 1 and restore("bad").audit_count == 0
}

expect {
    seeded = stdio_update(stdio_init(0), "create ISS-1")
    missing = stdio_update(seeded, "move ISS-2 review")
    wrong_column = stdio_update(seeded, "move ISS-1 imaginary")
    moved = stdio_update(wrong_column, "move ISS-1 review")
    board = stdio_update(moved, "board")
    stdio_view(missing) == "ERR: issue_not_found"
    and missing.stdio_issues == seeded.stdio_issues
    and missing.audit_count == seeded.audit_count
    and stdio_view(wrong_column) == "ERR: unknown_status"
    and wrong_column.stdio_issues == seeded.stdio_issues
    and wrong_column.audit_count == seeded.audit_count
    and stdio_view(moved) == "MOVED ISS-1 status=review"
    and moved.stdio_issues == [{ key: "ISS-1", status: "review" }]
    and moved.audit_count == seeded.audit_count + 1
    and stdio_view(board) == "BOARD issues=1 edges=0"
}

expect {
    created = update(init(0), 1, "{\"kind\":\"Create\",\"id\":1,\"title\":\"Original\",\"priority\":\"high\",\"sprint\":\"S1\",\"labels\":[\"keep\"]}")
    moved = update(created, 1, "{\"kind\":\"Move\",\"id\":1,\"status\":\"todo\"}")
    replay = update(moved, 1, "{\"kind\":\"Create\",\"id\":1,\"title\":\"New title\"}")
    line_created = stdio_update(stdio_init(0), "create ISS-1")
    line_moved = stdio_update(line_created, "move ISS-1 review")
    line_replay = stdio_update(line_moved, "create ISS-1")
    created.outcome == "created" and moved.outcome == "moved"
    and replay.outcome == "already-exists"
    and replay.issues == moved.issues and replay.audit_count == moved.audit_count
    and stdio_view(line_created) == "CREATED ISS-1 status=backlog"
    and stdio_view(line_replay) == "ERR: issue_already_exists"
    and line_replay.stdio_issues == [{ key: "ISS-1", status: "review" }]
    and line_replay.audit_count == line_moved.audit_count
}

# Challenge: win all five rounds (answers 3, 1, 2, 1, 2), then `next` starts
# the harder level 2 and `quit` exits back to idle.
expect {
    g0 = stdio_update(stdio_init(0), "challenge")
    g1 = stdio_update(g0, "3")
    g2 = stdio_update(g1, "next")
    g3 = stdio_update(g2, "answer 1")
    g4 = stdio_update(g3, "next")
    g5 = stdio_update(g4, "2")
    g6 = stdio_update(g5, "next")
    g7 = stdio_update(g6, "answer 1")
    g8 = stdio_update(g7, "next")
    g9 = stdio_update(g8, "2")
    ng = stdio_update(g9, "next")
    out = stdio_update(ng, "quit")
    g0.ch_state == "playing" and g0.ch_round == 1.U64 and g0.ch_lives == 3.U64
    and Str.contains(stdio_view(g0), "Goal: clear 5 triage rounds")
    and Str.contains(stdio_view(g0), "[Challenge] [Hint] [Next] [Help]")
    and g1.ch_state == "round_won" and g1.ch_score == 100.I64
    and g9.ch_state == "won" and g9.ch_score == 1250.I64
    and g9.ch_lives == 3.U64 and g9.ch_streak == 5.U64 and g9.ch_best == 5.U64
    and Str.contains(stdio_view(g9), "WIN grade=S")
    and Str.contains(view(g9), "Score: 1250")
    and Str.contains(view(g9), "[Challenge] [Hint] [Next] [Help]")
    and ng.ch_state == "playing" and ng.ch_level == 2.U64 and ng.ch_round == 1.U64
    and ng.ch_score == 0.I64 and ng.ch_lives == 3.U64
    and Str.contains(stdio_view(ng), "ISS-102")
    and out.ch_state == "idle" and Str.contains(stdio_view(out), "CHALLENGE_EXIT")
    and g9.audit_count == 0.U64
}

# Challenge: lose all 3 lives on round 1 (correct is 3), DANGER on the last
# life, then `next` retries the same level and `lab` exits.
expect {
    g0 = stdio_update(stdio_init(0), "play")
    g1 = stdio_update(g0, "answer 1")
    g2 = stdio_update(g1, "2")
    g3 = stdio_update(g2, "answer 4")
    retry = stdio_update(g3, "next")
    out = stdio_update(retry, "lab")
    g1.ch_lives == 2.U64 and g1.ch_state == "playing" and g1.ch_streak == 0.U64
    and g2.ch_lives == 1.U64 and Str.contains(stdio_view(g2), "DANGER: last life!")
    and Str.contains(view(g2), "DANGER: last life!")
    and g3.ch_state == "lost" and g3.ch_lives == 0.U64 and g3.ch_score == 0.I64
    and Str.contains(stdio_view(g3), "LOSE grade=F")
    and retry.ch_state == "playing" and retry.ch_level == 1.U64
    and retry.ch_round == 1.U64 and retry.ch_lives == 3.U64
    and out.ch_state == "idle" and Str.contains(stdio_view(out), "CHALLENGE_EXIT")
}

# Challenge: hint costs 30 once per round, invalid answers and early `next`
# cost no life, a cleared round cannot be scored twice, `next` advances.
expect {
    g0 = stdio_update(stdio_init(0), "challenge")
    h1 = stdio_update(g0, "hint")
    h2 = stdio_update(h1, "hint")
    bad1 = stdio_update(h2, "answer 9")
    bad2 = stdio_update(bad1, "answer x")
    early = stdio_update(bad2, "next")
    won_round = stdio_update(early, "3")
    again = stdio_update(won_round, "3")
    round2 = stdio_update(again, "next")
    help_text = stdio_update(round2, "help")
    h1.ch_score < 0.I64 and h1.ch_hints == 1.U64 and h1.ch_hint_used == Bool.True
    and Str.contains(stdio_view(h1), "HINT (-30):")
    and h2.ch_score == h1.ch_score and h2.ch_hints == 1.U64
    and bad1.ch_lives == 3.U64 and bad2.ch_lives == 3.U64 and bad2.ch_state == "playing"
    and early.ch_round == 1.U64 and early.ch_state == "playing"
    and won_round.ch_state == "round_won" and won_round.ch_score == 70.I64
    and again.ch_score == 70.I64 and again.ch_state == "round_won"
    and round2.ch_state == "playing" and round2.ch_round == 2.U64
    and round2.ch_hint_used == Bool.False
    and Str.contains(view(round2), "Round: 2/5")
    and Str.contains(stdio_view(help_text), "CHALLENGE COMMANDS:")
}

# Challenge snapshot round-trip mid-round, plus legacy/idle snapshot parity.
expect {
    g0 = stdio_update(stdio_init(0), "challenge")
    g1 = stdio_update(g0, "3")
    g2 = stdio_update(g1, "next")
    g3 = stdio_update(g2, "hint")
    snap = snapshot(g3)
    restored = restore(snap)
    answered = stdio_update(restored, "answer 1")
    legacy = restore("{\"v\":\"JIR1\",\"issues\":[],\"dag_edges\":[],\"soft_links\":[],\"audit_count\":7,\"outcome\":\"created\",\"sprint_filter\":\"\"}")
    Str.contains(snap, "\"challenge\":{")
    and restored.ch_state == "playing" and restored.ch_round == 2.U64
    and restored.ch_score == 70.I64 and restored.ch_hints == 1.U64
    and restored.ch_hint_used == Bool.True and restored.ch_lives == 3.U64
    and Str.contains(stdio_view(restored), "RESTORED")
    and Str.contains(stdio_view(restored), "Round: 2/5")
    and answered.ch_state == "round_won" and answered.ch_score == 245.I64
    and legacy.ch_state == "idle" and legacy.audit_count == 7.U64
    and legacy.stdio_reply == "READY jira"
    and snapshot(init(0)) == "{\"v\":\"JIR1\",\"issues\":[],\"dag_edges\":[],\"soft_links\":[],\"audit_count\":0,\"outcome\":\"init\",\"sprint_filter\":\"\"}"
}

# Idle behaviour is preserved, and the world/JSON + plain-text host paths
# drive the same challenge; tracker commands still work during a challenge.
expect {
    idle_help = stdio_update(stdio_init(0), "help")
    idle_quit = stdio_update(stdio_init(0), "quit")
    idle_bare = stdio_update(stdio_init(0), "1")
    w0 = update(init(0), 1, "{\"kind\":\"Challenge\"}")
    w1 = update(w0, 1, "{\"kind\":\"Answer\",\"answer\":3}")
    w2 = update(w1, 1, "next")
    w3 = update(w2, 1, "{\"kind\":\"Command\",\"text\":\"hint\"}")
    c1 = stdio_update(stdio_init(0), "challenge")
    c2 = stdio_update(c1, "create ISS-9")
    c3 = stdio_update(c2, "board")
    stdio_view(idle_help) == "COMMANDS: create <key> | move <key> <status> | link <from> <type> <to> | board | quit"
    and stdio_view(idle_quit) == "BYE"
    and stdio_view(idle_bare) == "ERR: unknown_command"
    and !(Str.contains(records(init(0)), "challenge"))
    and Str.contains(view(init(0)), "Goal: clear 5 triage rounds")
    and Str.contains(view(init(0)), "[Challenge] [Hint] [Next] [Help]")
    and w0.ch_state == "playing" and w0.outcome == "challenge-playing"
    and w1.ch_state == "round_won" and w1.ch_score == 100.I64
    and w2.ch_state == "playing" and w2.ch_round == 2.U64
    and w3.ch_hints == 1.U64 and w3.ch_score == 70.I64
    and stdio_view(c2) == "CREATED ISS-9 status=backlog"
    and stdio_view(c3) == "BOARD issues=1 edges=0"
    and c3.audit_count == 1.U64 and c3.ch_state == "playing"
}
