import lib.Line
import lib.RocJson
import lib.Ui
import layout.Layout
import widgets.AutoHints
import widgets.GraphExplorer
import primitives.Primitives
import transclude.Transclude
import issue_board_api.IssueBoardApi
import vault_api.VaultApi
import workspace_pages_api.WorkspacePagesApi
import primitives.OptionalCap

## Issue Board — Issue & Project Tracker.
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
##   and a HUD plus a state-appropriate declared `Buttons: [...]` row whose
##   labels dispatch exactly as typed (case/brackets tolerated).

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
    local_only : Bool,
    refused_caps : List(Str),
    issues : List(Issue),
    dag_edges : List(Edge),
    soft_links : List(Edge),
    audit_count : U64,
    outcome : Str,
    selected : U64,
    sprint_filter : Str,
    stdio_issues : List(StrIssue),
    stdio_edges : List(StrEdge),
    stdio_reply : Str,
    current_date : Str,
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
    ch_seed : U64,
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
    # A replay cannot request a host stream even before the first input.
    local_only: seed == 18446744073709551615,
    refused_caps: [],
    issues: [],
    dag_edges: [],
    soft_links: [],
    audit_count: 0,
    outcome: "init",
    selected: 0,
    sprint_filter: "",
    stdio_issues: [],
    stdio_edges: [],
    stdio_reply: "READY issue-board",
    current_date: board_date_for_seed(seed),
    ch_state: "idle",
    ch_level: 1,
    ch_round: 0,
    ch_score: 0,
    ch_lives: 3,
    ch_streak: 0,
    ch_best: 0,
    ch_hints: 0,
    ch_hint_used: Bool.False,
    ch_seed: seed % 4,
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

# --- WASM / World update ---------------------------------------------------

update : Model, U64, Str -> Model
update = |model, pid, ev|
    if pid == 0 {
        cap_res = OptionalCap.handle_cap_event(model.refused_caps, ev)
        if cap_res.handled {
            { ..model, refused_caps: cap_res.refused_caps, outcome: cap_res.notice }
        } else if cap_res.refused_caps != model.refused_caps {
            { ..model, refused_caps: cap_res.refused_caps }
        } else {
            model
        }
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
    kind = normalize_verb(RocJson.get_string_or(doc, "kind", ""))
    if kind == "submit" {
        tracker_submit(model, pid, doc)
    } else if kind == "trackerhelp" or kind == "challengehelp" {
        { ..model, outcome: kind }
    } else if kind == "select" and has_issue(model.issues, u64_field(doc, "id")) {
        { ..model, selected: u64_field(doc, "id"), outcome: "selected" }
    } else if kind == "create" {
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
                selected: id,
                issues: List.append(model.issues, issue),
                audit_count: model.audit_count + 1,
                outcome: "created",
            }
        }
    } else if kind == "move" {
        id = u64_field(doc, "id")
        next_st = lower_ascii(RocJson.get_string_or(doc, "status", ""))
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
    } else if kind == "link" {
        from_id = u64_field(doc, "from")
        to_id = u64_field(doc, "to")
        link_type = lower_ascii(RocJson.get_string_or(doc, "type", ""))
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
    } else if kind == "edit" {
        role = RocJson.get_string_or(doc, "role", "")
        if role == "viewer" or pid == 2 {
            { ..model, outcome: "cap_denied" }
        } else {
            id = u64_field(doc, "id")
            if !has_issue(model.issues, id) {
                { ..model, outcome: "refused" }
            } else {
                label = Str.trim(RocJson.get_string_or(doc, "add_label", ""))
                new_title = RocJson.get_string_or(doc, "title", "")
                new_prio = RocJson.get_string_or(doc, "priority", "")
                new_sprint = RocJson.get_string_or(doc, "sprint", "")
                next_issues = List.map(model.issues, |i| {
                    if i.id == id {
                        {
                            ..i,
                            labels: if label == "" or List.any(i.labels, |l| l == label) { i.labels } else { List.append(i.labels, label) },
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
    } else if kind == "filtersprint" {
        { ..model, sprint_filter: RocJson.get_string_or(doc, "sprint", ""), outcome: "filtered" }
    } else if kind == "challenge" or kind == "play" {
        challenge_outcome(stdio_update(model, "challenge"))
    } else if kind == "hint" {
        challenge_outcome(stdio_update(model, "hint"))
    } else if kind == "next" {
        challenge_outcome(stdio_update(model, "next"))
    } else if kind == "lab" {
        challenge_outcome(stdio_update(model, "lab"))
    } else if kind == "quit" and model.ch_state != "idle" {
        challenge_outcome(stdio_update(model, "quit"))
    } else if kind == "answer" {
        pick = u64_field(doc, "answer")
        pick2 = if pick == 0 { u64_field(doc, "choice") } else { pick }
        challenge_outcome(stdio_update(model, "answer ${U64.to_str(pick2)}"))
    } else if kind == "command" or kind == "text" or kind == "input" {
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

# Presentation-only selection. On restore or after filtering, fall back to
# the first visible issue. Bind each mutating form to the displayed ID.
visible = |model| List.keep_if(model.issues, |i| model.sprint_filter == "" or i.sprint == model.sprint_filter)

selection = |model, rows| match find_issue(rows, model.selected) {
    Ok(i) => i.id
    Err(_) => match List.get(rows, 0) {
        Ok(i) => i.id
        Err(_) => 0.U64
    }
}

link_types = ["blocks", "parent", "relates_to"]
priorities = ["low", "medium", "high", "critical"]

tracker_submit : Model, U64, RocJson -> Model
tracker_submit = |model, pid, doc| {
    form = RocJson.get_string_or(doc, "form_id", "")
    action = RocJson.get_string_or(doc, "action_id", "")
    values = RocJson.get_or_null(doc, "values")
    id = selection(model, visible(model))
    key = U64.to_str(id)
    refused = { ..model, outcome: "refused" }
    if form == "filter" and action == "filter" {
        { ..model, sprint_filter: Str.trim(RocJson.get_string_or(values, "filter", "")), outcome: "filtered" }
    } else if id == 0 or form != "${action}-${key}" {
        refused
    } else if action == "link" {
        relation = RocJson.get_string_or(values, "relation", "")
        target = RocJson.get_string_or(values, "target", "")
        match U64.from_str(target) {
            Ok(to) if has_issue(model.issues, to) and List.any(link_types, |t| t == relation) =>
                update(model, pid, "{\"kind\":\"Link\",\"from\":${key},\"to\":${U64.to_str(to)},\"type\":${Line.json_quote(relation)}}")
            _ => refused
        }
    } else if action == "sprint" or action == "add_label" or action == "priority" {
        value = Str.trim(RocJson.get_string_or(values, action, ""))
        if value == "" or (action == "priority" and !List.any(priorities, |p| p == value)) {
            refused
        } else {
            update(model, pid, "{\"kind\":\"Edit\",\"id\":${key},\"${action}\":${Line.json_quote(value)}}")
        }
    } else {
        refused
    }
}

# --- Stdio update / view ---------------------------------------------------

stdio_update : Model, Str -> Model
stdio_update = |model, raw_line| {
    cmd = Line.parse_line(raw_line)
    verb = normalize_verb(cmd.command)
    argc = arg_count(cmd)
    if verb == "" {
        if model.ch_state == "idle" {
            { ..model, stdio_reply: "ERR: empty_command - type help or challenge | Buttons: [Challenge] [Help]" }
        } else {
            { ..model, stdio_reply: challenge_reply(model, "ERR: empty_command - answer <1-4>, hint, next, or help") }
        }
    } else if argc > max_args(verb) {
        # Strict arity: extra words never act (e.g. `quit junk` must not
        # wipe a running challenge, `answer 3 junk` must not score).
        if is_challenge_verb(verb) or model.ch_state != "idle" {
            { ..model, stdio_reply: challenge_reply(model, "ERR: too many words for ${verb} - type help") }
        } else {
            { ..model, stdio_reply: "ERR: too many words for ${verb} - type help" }
        }
    } else {
    match verb {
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
            { ..model, stdio_reply: "LAB: no challenge running - type challenge/play to start | Buttons: [Challenge] [Help]" }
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
            st = lower_ascii(Line.arg(cmd, 1) ?? "")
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
            rel = lower_ascii(Line.arg(cmd, 1) ?? "")
            b = Line.arg(cmd, 2) ?? ""
            if a == "" or rel == "" or b == "" {
                { ..model, stdio_reply: "ERR: usage link <from> <type> <to>" }
            } else if rel != "blocks" and rel != "parent" and rel != "relates_to" {
                { ..model, stdio_reply: "ERR: unknown_link_type - use blocks, parent, or relates_to" }
            } else if rel != "relates_to" and (a == b or str_can_reach(model.stdio_edges, [b], [], a, List.len(model.stdio_edges) + 4)) {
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
        "graph" => {
            sub = Line.arg(cmd, 0) ?? ""
            if sub == "export" {
                exported = board_graph_records(model)
                { ..model, stdio_reply: if exported == "" { "GRAPH_EXPORT empty" } else { exported } }
            } else if sub == "" {
                {
                    ..model,
                    stdio_reply: "GRAPH issues=${U64.to_str(List.len(model.stdio_issues) + List.len(model.issues))} edges=${U64.to_str(List.len(model.stdio_edges) + List.len(model.dag_edges) + List.len(model.soft_links))}",
                }
            } else {
                { ..model, stdio_reply: "ERR: usage: graph [export]" }
            }
        }
        "links" => {
            refs = board_cross_refs(model)
            { ..model, stdio_reply: "LINKS count=${U64.to_str(List.len(refs))} refs=${Str.join_with(refs, ",")}" }
        }
        "explore" => {
            arg = Line.arg(cmd, 0) ?? ""
            { ..model, stdio_reply: explore_board_graph(model, arg) }
        }
        "hints" => {
            arg = Str.join_with(cmd.args, " ")
            { ..model, stdio_reply: board_auto_hints(model, arg) }
        }
        "date" => {
            arg = Primitives.trim_ascii(Str.join_with(cmd.args, " "))
            if arg == "" {
                { ..model, stdio_reply: "DATE ${model.current_date}" }
            } else {
                { ..model, current_date: arg, stdio_reply: "OK date ${arg}" }
            }
        }
        "transclude" => {
            arg = Primitives.trim_ascii(Str.drop_prefix(Primitives.trim_ascii(raw_line), cmd.command))
            body = if arg == "" { "@ref(target=\"${IssueBoardApi.board_uri("main")}\")" } else { arg }
            refs = resolve_board_refs(model, body)
            snap = Transclude.instantiate(body, model.current_date, "v1", refs)
            { ..model, stdio_reply: "TRANSCLUDE sha=${snap.manifest.instantiation_sha} date=${model.current_date} refs=${U64.to_str(List.len(refs))} uri=${IssueBoardApi.board_uri("main")} body=${snap.rendered_body}" }
        }
        "pin" => {
            arg = Primitives.trim_ascii(Str.drop_prefix(Primitives.trim_ascii(raw_line), cmd.command))
            source = if Str.contains(arg, "@ref(") {
                arg
            } else if Str.starts_with(arg, "[[") and Str.ends_with(arg, "]]") {
                inner = Primitives.trim_ascii(Str.drop_suffix(Str.drop_prefix(arg, "[["), "]]"))
                match IssueBoardApi.parse_issue_ref(inner) {
                    Ok(ikey) => "@ref(target=\"${IssueBoardApi.issue_uri(ikey)}\")"
                    Err(_) => "@ref(target=\"${inner}\")"
                }
            } else {
                key = if arg == "" { "ID-1" } else { arg }
                "@ref(target=\"${IssueBoardApi.issue_uri(key)}\")"
            }
            refs = resolve_board_refs(model, source)
            snap = Transclude.pin_snapshot(Transclude.instantiate(source, model.current_date, "v1", refs))
            { ..model, stdio_reply: "PINNED sha=${snap.manifest.instantiation_sha} date=${model.current_date} source=${snap.source_body}" }
        }
        "reset" => {
            fresh = init(model.ch_seed)
            { ..fresh, local_only: model.local_only, stdio_reply: "OK reset" }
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
                stdio_reply: "CHALLENGE COMMANDS: challenge/play | answer <1-4> or bare 1-4 | hint (-30, once per round) | next (harder after a win, retry after a loss) | quit/lab to exit | help | ${challenge_buttons(model)}",
            }
        }
        _ => { ..model, stdio_reply: "ERR: unknown_command - type help" }
    }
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

lower_ascii : Str -> Str
lower_ascii = |text| Str.from_utf8_lossy(List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

# Button labels dispatch exactly as typed: `Challenge`, `[Challenge]`, and
# `challenge` are the same verb. Only the verb is normalized; arguments
# (issue keys) keep their case.
normalize_verb : Str -> Str
normalize_verb = |raw| {
    lowered = lower_ascii(Str.trim(raw))
    if Str.starts_with(lowered, "[") and Str.ends_with(lowered, "]") and Str.count_utf8_bytes(lowered) > 2 {
        Str.trim(Str.from_utf8_lossy(List.drop_first(List.drop_last(Str.to_utf8(lowered), 1), 1)))
    } else {
        lowered
    }
}

arg_count = |cmd|
    if (Line.arg(cmd, 3) ?? "") != "" { 4 }
    else if (Line.arg(cmd, 2) ?? "") != "" { 3 }
    else if (Line.arg(cmd, 1) ?? "") != "" { 2 }
    else if (Line.arg(cmd, 0) ?? "") != "" { 1 }
    else { 0 }

max_args : Str -> U64
max_args = |verb| match verb {
    "answer" => 1
    "create" => 1
    "move" => 2
    "link" => 3
    "graph" => 1
    "explore" => 1
    "hints" => 8
    "date" => 1
    "transclude" => 8
    "pin" => 8
    "reset" => 0
    _ => 0
}

is_challenge_verb : Str -> Bool
is_challenge_verb = |verb|
    verb == "challenge" or verb == "play" or verb == "answer" or verb == "hint"
    or verb == "next" or verb == "lab" or verb == "1" or verb == "2"
    or verb == "3" or verb == "4"

is_challenge_text : Model, Str -> Bool
is_challenge_text = |model, text| {
    c = normalize_verb(Line.parse_line(text).command)
    # `help`/`quit` dispatch in every state (the idle Help button must not
    # be dead on text-box hosts); bare digits only while a challenge runs.
    (is_challenge_verb(c) and c != "1" and c != "2" and c != "3" and c != "4")
    or c == "help"
    or c == "quit"
    or (model.ch_state != "idle" and (c == "1" or c == "2" or c == "3" or c == "4"))
}

challenge_outcome : Model -> Model
challenge_outcome = |model| { ..model, outcome: "challenge-${model.ch_state}" }

challenge_question_base : U64, U64 -> ChallengeQ
challenge_question_base = |lvl_raw, rnd| {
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

# Options rotate by (seed + level - 1) % 4, so a memorized answer sequence
# from one seed/level does not replay verbatim on the next; seed 0 level 1
# is the unrotated original.
challenge_question : U64, U64, U64 -> ChallengeQ
challenge_question = |seed, lvl_raw, rnd| {
    q = challenge_question_base(lvl_raw, rnd)
    lvl = if lvl_raw == 0 { 1 } else { lvl_raw }
    shift = (seed + lvl - 1) % 4
    if shift == 0 {
        q
    } else {
        {
            ..q,
            options: [
                challenge_option_at(q, shift % 4),
                challenge_option_at(q, (shift + 1) % 4),
                challenge_option_at(q, (shift + 2) % 4),
                challenge_option_at(q, (shift + 3) % 4),
            ],
            answer: ((q.answer + 3 - shift) % 4) + 1,
        }
    }
}

challenge_buttons : Model -> Str
challenge_buttons = |model|
    if model.ch_state == "playing" {
        "Buttons: [1] [2] [3] [4] [Hint] [Help]"
    } else if model.ch_state == "round_won" {
        "Buttons: [Next] [Help]"
    } else if model.ch_state == "won" or model.ch_state == "lost" {
        "Buttons: [Next] [Challenge] [Help]"
    } else {
        "Buttons: [Challenge] [Help]"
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
        q = challenge_question(model.ch_seed, model.ch_level, model.ch_round)
        "${prefix} | ${challenge_hud(model)} | Q: ${q.prompt} | ${challenge_options_text(q)} | ${challenge_buttons(model)} | answer <1-4> or bare 1-4, hint -30"
    } else if model.ch_state == "round_won" {
        "${prefix} | ${challenge_hud(model)} | Round ${U64.to_str(model.ch_round)} cleared - type next for round ${U64.to_str(model.ch_round + 1)} (harder) | ${challenge_buttons(model)}"
    } else if model.ch_state == "won" {
        "${prefix} WIN grade=${challenge_grade(model)} | ${challenge_hud(model)} | next = harder level ${U64.to_str(model.ch_level + 1)}, challenge = restart level 1, quit/lab = exit | ${challenge_buttons(model)}"
    } else if model.ch_state == "lost" {
        "${prefix} LOSE grade=${challenge_grade(model)} | ${challenge_hud(model)} | next = retry level ${U64.to_str(model.ch_level)}, challenge = restart level 1, quit/lab = exit | ${challenge_buttons(model)}"
    } else {
        "${prefix} | ${challenge_hud(model)} | Type challenge/play to start | ${challenge_buttons(model)}"
    }

challenge_prompt_text : Model -> Str
challenge_prompt_text = |model|
    if model.ch_state == "playing" {
        "Q: ${challenge_question(model.ch_seed, model.ch_level, model.ch_round).prompt}"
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
        challenge_options_text(challenge_question(model.ch_seed, model.ch_level, model.ch_round))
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
        stdio_reply: "CHALLENGE_EXIT final score=${I64.to_str(model.ch_score)} level=${U64.to_str(model.ch_level)} round=${U64.to_str(model.ch_round)}/5 state=${model.ch_state} | back to the tracker lab | Buttons: [Challenge] [Help]",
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
    } else if pick == challenge_question(model.ch_seed, model.ch_level, model.ch_round).answer {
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
        q = challenge_question(model.ch_seed, model.ch_level, model.ch_round)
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
                if e.kind != "relates_to" and e.from == cur and !List.any(next_visited, |v| v == e.to) and !List.any(inner, |x| x == e.to) {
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

    visible_issues = visible(model)
    selected = selection(model, visible_issues)
    controls = match find_issue(visible_issues, selected) {
        Err(_) => Ui.text(if List.is_empty(model.issues) { "Create a local issue to get started." } else { "No matches. Clear the sprint filter to see all issues." })
        Ok(issue) => {
            key = U64.to_str(issue.id)
            adjacent = List.keep_if(["backlog", "todo", "in_progress", "review", "done"], |st|
                status_rank(st) + 1 == status_rank(issue.status) or status_rank(st) == status_rank(issue.status) + 1)
            moves = List.map(adjacent, |st| Ui.button("{\"kind\":\"Move\",\"id\":${key},\"status\":\"${st}\"}", "Move to ${st}"))
            others = List.keep_if(model.issues, |i| i.id != issue.id)
            links = if List.is_empty(others) {
                Ui.text("Create another issue to add a link.")
            } else {
                Ui.form("link-${key}", [
                    Ui.choice_field("Relationship", "relation", List.map(link_types, |t| { value: t, label: t }), "blocks"),
                    Ui.choice_field("Target issue", "target", List.map(others, |i| { value: U64.to_str(i.id), label: i.key }), ""),
                    Ui.button("link", "Add link"),
                ])
            }
            hard = List.keep_if(model.dag_edges, |e| e.from == issue.id)
            soft = List.keep_if(model.soft_links, |e| e.from == issue.id)
            Ui.panel("ISS-${key} · ${issue.title}", [
                Ui.text("Status: ${issue.status} · Priority: ${issue.priority}"),
                Ui.section("Change status", moves),
                Ui.form("priority-${key}", [
                    Ui.choice_field("New priority", "priority", List.map(List.keep_if(priorities, |p| p != issue.priority), |p| { value: p, label: p }), ""),
                    Ui.button("priority", "Set priority"),
                ]),
                Ui.text(if issue.sprint == "" { "No sprint" } else { "Sprint: ${issue.sprint}" }),
                Ui.form("sprint-${key}", [Ui.field("text", "New sprint", "sprint", ""), Ui.button("sprint", "Assign sprint")]),
                Ui.text(if List.is_empty(issue.labels) { "No labels" } else { "Labels: ${Str.join_with(issue.labels, ", ")}" }),
                Ui.form("add_label-${key}", [Ui.field("text", "New label", "add_label", ""), Ui.button("add_label", "Add label")]),
                Ui.text("Hard links to: ${Str.join_with(List.map(hard, |e| U64.to_str(e.to)), ", ")} · Related to: ${Str.join_with(List.map(soft, |e| U64.to_str(e.to)), ", ")}"),
                links,
            ])
        }
    }

    sidebar_node = Ui.sidebar("Filters", [
        Ui.form("filter", [Ui.field("text", "Sprint (blank for all)", "filter", model.sprint_filter), Ui.button("filter", "Filter issues")]),
        Ui.button("{\"kind\":\"FilterSprint\"}", "Show all sprints"),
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
        Ui.table_with_caps("Issues", Ui.default_table_caps, List.concat([header_row], issue_rows)),
        Ui.section("Select issue", List.map(visible_issues, |i| Ui.button("{\"kind\":\"Select\",\"id\":${U64.to_str(i.id)}}", "Select ${i.key}"))),
        Ui.text(if model.outcome == "refused-cycle" { "Link refused. Hard dependencies cannot form a cycle." } else { "Result: ${model.outcome}" }),
        controls,
    ])

    # Arcade challenge HUD: goal/score/round in plain view text, a literal
    # bracket button row for text hosts, and declared semantic buttons so
    # default-controls / text-box / Quake-terminal hosts can all drive it.
    challenge_panel = Ui.panel("Arcade Challenge", [
        Ui.text(challenge_hud(model)),
        Ui.text(challenge_prompt_text(model)),
        Ui.text(challenge_choices_text(model)),
        Ui.text(if model.ch_state == "playing" and model.ch_hint_used { challenge_question(model.ch_seed, model.ch_level, model.ch_round).hint_text } else { "" }),
        Ui.text(challenge_buttons(model)),
        Ui.section("Play", if model.ch_state == "playing" {
            [Ui.button("answer 1", "1"), Ui.button("answer 2", "2"), Ui.button("answer 3", "3"), Ui.button("answer 4", "4"), Ui.button("hint", "Hint"), Ui.button("lab", "Exit challenge")]
        } else if model.ch_state == "round_won" {
            [Ui.button("next", "Next"), Ui.button("lab", "Exit challenge")]
        } else if model.ch_state == "idle" {
            [Ui.button("challenge", "Challenge")]
        } else {
            [Ui.button("next", "Next"), Ui.button("challenge", "Challenge"), Ui.button("lab", "Exit challenge")]
        }),
        Ui.button("{\"kind\":\"ChallengeHelp\"}", "Challenge Help"),
        Ui.text(if model.outcome == "challengehelp" { "Start Challenge, then answer 1–4. Hint costs 30 points. Next advances or retries. Type lab to exit." } else { "" }),
    ])

    body = match bp {
        SM => Ui.section("Board Compact", [board_panel, sidebar_node])
        _ => Ui.split("h", [22, 78], [sidebar_node, board_panel])
    }
    status = Ui.status_bar_text(
        "issue-board",
        "issues=${U64.to_str(List.len(model.issues))} dag=${U64.to_str(List.len(model.dag_edges))} audit=${U64.to_str(model.audit_count)} outcome=${model.outcome} panes=${U64.to_str(List.len(slots))} bp=${bp_str}",
    )
    doc = Ui.doc(
        "Issue Board",
        Ui.document([Ui.page("Issue Board", [
            Ui.button("{\"kind\":\"TrackerHelp\"}", "Tracker Help"),
            Ui.text(if model.outcome == "trackerhelp" {
                "Use New issue or send create Plan a trip. Select an issue to move one step, set priority, assign a sprint or add labels. Filter by sprint name. Link to another issue with blocks or parent (no cycles), or relates_to for a soft link. Changes stay in this local session."
            } else { "" }),
            body, challenge_panel, status,
        ])]),
        [
            Ui.action("create", "create_issue", "Create Issue"),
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
        board_host_wants_json("")
    }

records : Model -> Str
records = |model| {
    issues_j = Str.join_with(List.map(model.issues, encode_issue), ",")
    hard_j = Str.join_with(List.map(model.dag_edges, encode_edge), ",")
    soft_j = Str.join_with(List.map(model.soft_links, encode_edge), ",")
    graph_j = Line.json_quote(board_graph_records(model))
    "{\"issues\":[${issues_j}],\"dag_edges\":[${hard_j}],\"soft_links\":[${soft_j}],\"audit_count\":${U64.to_str(model.audit_count)},\"outcome\":${Line.json_quote(model.outcome)},\"sprint_filter\":${Line.json_quote(model.sprint_filter)},\"graph_records\":${graph_j}}"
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
    local_j = if model.local_only { ",\"local_only\":1" } else { "" }
    issues_j = Str.join_with(List.map(model.issues, encode_issue), ",")
    hard_j = Str.join_with(List.map(model.dag_edges, encode_edge), ",")
    soft_j = Str.join_with(List.map(model.soft_links, encode_edge), ",")
    # Additive only: an idle challenge adds nothing, so the idle snapshot is
    # byte-identical to legacy JIR1 for ordinary launches.
    challenge_j = if model.ch_state == "idle" {
        ""
    } else {
        ",\"challenge\":{\"state\":${Line.json_quote(model.ch_state)},\"level\":${U64.to_str(model.ch_level)},\"round\":${U64.to_str(model.ch_round)},\"score\":${I64.to_str(model.ch_score)},\"lives\":${U64.to_str(model.ch_lives)},\"streak\":${U64.to_str(model.ch_streak)},\"best\":${U64.to_str(model.ch_best)},\"hints\":${U64.to_str(model.ch_hints)},\"hint_used\":${if model.ch_hint_used { "1" } else { "0" }},\"seed\":${U64.to_str(model.ch_seed)}}"
    }
    date_j = if model.current_date != board_date_for_seed(0) { ",\"current_date\":${Line.json_quote(model.current_date)}" } else { "" }
    "{\"v\":\"JIR1\",\"issues\":[${issues_j}],\"dag_edges\":[${hard_j}],\"soft_links\":[${soft_j}],\"audit_count\":${U64.to_str(model.audit_count)},\"outcome\":${Line.json_quote(model.outcome)},\"sprint_filter\":${Line.json_quote(model.sprint_filter)}${challenge_j}${local_j}${date_j}}"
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
                status: if status_rank(lower_ascii(RocJson.get_string_or(item, "status", ""))) == 255 { "backlog" } else { lower_ascii(RocJson.get_string_or(item, "status", "")) },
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
            # Tampered snapshots are clamped to reachable states: no
            # forged win/score/lives/streak, no overflow-sized fields.
            ch_level_c = clamp_u64(u64_field(ch, "level"), 1, 999)
            ch_round_c = if ch_state_raw == "won" { 5 }
                else if ch_state_raw == "round_won" { clamp_u64(u64_field(ch, "round"), 1, 4) }
                else { clamp_u64(u64_field(ch, "round"), 1, 5) }
            cleared = if ch_state_raw == "round_won" or ch_state_raw == "won" { ch_round_c } else { ch_round_c - 1 }
            ch_lives_c = if ch_state_raw == "lost" { 0 } else { clamp_u64(u64_field(ch, "lives"), 1, 3) }
            ch_hint_used_c = u64_field(ch, "hint_used") == 1.U64
            hints_cap = if ch_hint_used_c { ch_round_c } else { ch_round_c - 1 }
            ch_hints_c = clamp_u64(if ch_hint_used_c and u64_field(ch, "hints") == 0 { 1 } else { u64_field(ch, "hints") }, 0, hints_cap)
            ch_streak_c = if ch_state_raw == "lost" { 0 } else { clamp_u64(u64_field(ch, "streak"), 0, cleared) }
            ch_best_c = clamp_u64(u64_field(ch, "best"), ch_streak_c, cleared)
            gross = if cleared == 0 { 0 } else { cleared * 100 + 75 * cleared * (cleared - 1) / 2 + 50 * (ch_level_c - 1) * cleared }
            score_cap = gross.to_i64_wrap() - 30 * ch_hints_c.to_i64_wrap()
            score_floor = 0.I64 - 30 * ch_hints_c.to_i64_wrap()
            ch_score_c = if i64_field(ch, "score") > score_cap { score_cap }
                else if i64_field(ch, "score") < score_floor { score_floor }
                else { i64_field(ch, "score") }
            base = {
                local_only: u64_field(doc, "local_only") == 1,
                selected: 0,
                refused_caps: [],
                issues: issues,
                dag_edges: hard,
                soft_links: soft,
                audit_count: clamp_u64(u64_field(doc, "audit_count"), 0, 999999999),
                outcome: RocJson.get_string_or(doc, "outcome", ""),
                sprint_filter: RocJson.get_string_or(doc, "sprint_filter", ""),
                stdio_issues: [],
                stdio_edges: [],
                stdio_reply: "READY issue-board",
                current_date: RocJson.get_string_or(doc, "current_date", board_date_for_seed(0)),
                ch_state: if ch_active { ch_state_raw } else { "idle" },
                ch_level: if ch_active { ch_level_c } else { 1 },
                ch_round: if ch_active { ch_round_c } else { 0 },
                ch_score: if ch_active { ch_score_c } else { 0 },
                ch_lives: if ch_active { ch_lives_c } else { 3 },
                ch_streak: if ch_active { ch_streak_c } else { 0 },
                ch_best: if ch_active { ch_best_c } else { 0 },
                ch_hints: if ch_active { ch_hints_c } else { 0 },
                ch_hint_used: ch_active and ch_hint_used_c,
                ch_seed: if ch_active { u64_field(ch, "seed") % 4 } else { 0 },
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

clamp_u64 : U64, U64, U64 -> U64
clamp_u64 = |n, lo, hi| if n < lo { lo } else if n > hi { hi } else { n }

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
    and Str.contains(stdio_view(g0), "Buttons: [1] [2] [3] [4] [Hint] [Help]")
    and g1.ch_state == "round_won" and g1.ch_score == 100.I64
    and g9.ch_state == "won" and g9.ch_score == 1250.I64
    and g9.ch_lives == 3.U64 and g9.ch_streak == 5.U64 and g9.ch_best == 5.U64
    and Str.contains(stdio_view(g9), "WIN grade=S")
    and Str.contains(view(g9), "Score: 1250")
    and Str.contains(view(g9), "Buttons: [Next] [Challenge] [Help]")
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
    and legacy.stdio_reply == "READY issue-board"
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
    and Str.contains(view(init(0)), "Buttons: [Challenge] [Help]")
    and w0.ch_state == "playing" and w0.outcome == "challenge-playing"
    and w1.ch_state == "round_won" and w1.ch_score == 100.I64
    and w2.ch_state == "playing" and w2.ch_round == 2.U64
    and w3.ch_hints == 1.U64 and w3.ch_score == 70.I64
    and stdio_view(c2) == "CREATED ISS-9 status=backlog"
    and stdio_view(c3) == "BOARD issues=1 edges=0"
    and c3.audit_count == 1.U64 and c3.ch_state == "playing"
}

# Button labels dispatch exactly as typed (capitalized and bracketed),
# extra words never act, empty input is explained, and the seed rotates
# the options so a memorized sequence does not replay verbatim.
expect {
    g0 = stdio_update(stdio_init(0), "[Challenge]")
    h1 = stdio_update(g0, "[Hint]")
    junk = stdio_update(h1, "ANSWER 3 junk")
    won_round = stdio_update(junk, "[3]")
    round2 = stdio_update(won_round, "[Next]")
    quit_junk = stdio_update(round2, "quit junk")
    help_text = stdio_update(quit_junk, "Help")
    empty = stdio_update(help_text, "")
    w_help = update(init(0), 1, "Help")
    w_start = update(init(0), 1, "[Challenge]")
    w_hint = update(w_start, 1, "{\"kind\":\"hint\"}")
    seeded = stdio_update(stdio_init(1), "challenge")
    seeded_restored = restore(snapshot(seeded))
    seeded_answer = stdio_update(seeded_restored, "answer 2")
    g0.ch_state == "playing" and h1.ch_score == -30.I64 and h1.ch_hints == 1.U64
    and junk.ch_state == "playing" and junk.ch_score == -30.I64 and junk.ch_lives == 3.U64
    and Str.contains(stdio_view(junk), "ERR: too many words for answer")
    and won_round.ch_state == "round_won" and won_round.ch_score == 70.I64
    and round2.ch_state == "playing" and round2.ch_round == 2.U64
    and quit_junk.ch_state == "playing" and quit_junk.ch_round == 2.U64
    and Str.contains(stdio_view(help_text), "CHALLENGE COMMANDS:")
    and Str.contains(stdio_view(empty), "ERR: empty_command") and empty.ch_state == "playing"
    and w_help.ch_state == "idle" and Str.contains(stdio_view(w_help), "COMMANDS:")
    and w_start.ch_state == "playing" and w_hint.ch_hints == 1.U64 and w_hint.ch_score == -30.I64
    and Str.contains(stdio_view(seeded), "1) todo")
    and seeded_restored.ch_seed == 1.U64
    and seeded_answer.ch_state == "round_won" and seeded_answer.ch_score == 100.I64
}

# Level 2 rotates every answer position by one (seed 0), so the level-1
# sequence no longer wins; the rotated sequence wins with escalated points.
expect {
    g0 = stdio_update(stdio_init(0), "challenge")
    g1 = stdio_update(g0, "3")
    g2 = stdio_update(stdio_update(g1, "next"), "1")
    g3 = stdio_update(stdio_update(g2, "next"), "2")
    g4 = stdio_update(stdio_update(g3, "next"), "1")
    g5 = stdio_update(stdio_update(g4, "next"), "2")
    l2 = stdio_update(g5, "next")
    a1 = stdio_update(l2, "2")
    a2 = stdio_update(stdio_update(a1, "next"), "4")
    a3 = stdio_update(stdio_update(a2, "next"), "1")
    a4 = stdio_update(stdio_update(a3, "next"), "4")
    a5 = stdio_update(stdio_update(a4, "next"), "1")
    g5.ch_state == "won" and l2.ch_level == 2.U64
    and a1.ch_score == 150.I64 and a5.ch_state == "won" and a5.ch_score == 1500.I64
    and Str.contains(stdio_view(a5), "WIN grade=S")
    and Str.contains(stdio_view(a5), "Buttons: [Next] [Challenge] [Help]")
}

# Tampered snapshots clamp to reachable states: no forged score, lives,
# streak, hints, or overflow-sized level/round.
expect {
    forged_won = restore("{\"v\":\"JIR1\",\"issues\":[],\"dag_edges\":[],\"soft_links\":[],\"audit_count\":0,\"outcome\":\"\",\"sprint_filter\":\"\",\"challenge\":{\"state\":\"won\",\"level\":1,\"round\":1,\"score\":999999,\"lives\":99,\"streak\":99,\"best\":99,\"hints\":99,\"hint_used\":0}}")
    forged_play = restore("{\"v\":\"JIR1\",\"issues\":[],\"dag_edges\":[],\"soft_links\":[],\"audit_count\":999999999999,\"outcome\":\"\",\"sprint_filter\":\"\",\"challenge\":{\"state\":\"playing\",\"level\":999999,\"round\":99,\"score\":999999999,\"lives\":0,\"streak\":99,\"best\":99,\"hints\":99,\"hint_used\":1}}")
    forged_floor = restore("{\"v\":\"JIR1\",\"issues\":[],\"dag_edges\":[],\"soft_links\":[],\"audit_count\":0,\"outcome\":\"\",\"sprint_filter\":\"\",\"challenge\":{\"state\":\"playing\",\"level\":0,\"round\":0,\"score\":-9999,\"lives\":99,\"streak\":5,\"best\":5,\"hints\":0,\"hint_used\":0}}")
    forged_lost = restore("{\"v\":\"JIR1\",\"issues\":[],\"dag_edges\":[],\"soft_links\":[],\"audit_count\":0,\"outcome\":\"\",\"sprint_filter\":\"\",\"challenge\":{\"state\":\"lost\",\"level\":1,\"round\":2,\"score\":9999,\"lives\":3,\"streak\":3,\"best\":9,\"hints\":0,\"hint_used\":0}}")
    forged_won.ch_round == 5.U64 and forged_won.ch_lives == 3.U64
    and forged_won.ch_streak == 5.U64 and forged_won.ch_best == 5.U64
    and forged_won.ch_hints == 4.U64 and forged_won.ch_score == 1130.I64
    and forged_play.ch_level == 999.U64 and forged_play.ch_round == 5.U64
    and forged_play.ch_lives == 1.U64 and forged_play.ch_streak == 4.U64
    and forged_play.ch_hints == 5.U64 and forged_play.ch_score == 200300.I64
    and forged_play.audit_count == 999999999.U64
    and forged_floor.ch_level == 1.U64 and forged_floor.ch_round == 1.U64
    and forged_floor.ch_score == 0.I64 and forged_floor.ch_lives == 3.U64
    and forged_floor.ch_streak == 0.U64 and forged_floor.ch_best == 0.U64
    and forged_lost.ch_lives == 0.U64 and forged_lost.ch_streak == 0.U64
    and forged_lost.ch_best == 1.U64 and forged_lost.ch_score == 100.I64
}

# Tracker verbs are case-insensitive, link types are validated (parent
# cycles rejected like blocks), and extra words never act.
expect {
    s1 = stdio_update(stdio_init(0), "CREATE ISS-1")
    s2 = stdio_update(s1, "move ISS-1 REVIEW")
    bad_link = stdio_update(s2, "link ISS-1 bogus ISS-2")
    p1 = stdio_update(bad_link, "link ISS-1 parent ISS-2")
    p2 = stdio_update(p1, "link ISS-2 parent ISS-1")
    board_junk = stdio_update(p2, "board junk")
    create_junk = stdio_update(board_junk, "create ISS-9 junk")
    stdio_view(s1) == "CREATED ISS-1 status=backlog"
    and stdio_view(s2) == "MOVED ISS-1 status=review"
    and Str.contains(stdio_view(bad_link), "ERR: unknown_link_type")
    and List.len(bad_link.stdio_edges) == 0
    and stdio_view(p1) == "LINKED ISS-1 parent ISS-2"
    and stdio_view(p2) == "ERR: refused-cycle" and List.len(p2.stdio_edges) == 1
    and Str.contains(stdio_view(board_junk), "ERR: too many words for board")
    and Str.contains(stdio_view(create_junk), "ERR: too many words for create")
    and List.len(create_junk.stdio_issues) == 1
}

# Oracle: the preset suppresses only the stream. Save and restore preserve
# that choice and the actual participant edit. Ordinary saves stay unmarked.
expect {
    normal = init(13)
    offline = init(18446744073709551615)
    edited = update(offline, 1, "{\"kind\":\"Create\",\"id\":1,\"title\":\"Plan a trip\"}")
    saved = snapshot(edited)
    loaded = restore(saved)
    wants(normal) == board_host_wants_json("")
    and wants(init(18446744073709551614)) == wants(normal)
    and !(Str.contains(snapshot(normal), "local_only"))
    and wants(restore(snapshot(normal))) == wants(normal)
    and wants(offline) == "{\"v\":1,\"subscribe\":[],\"requests\":[]}"
    and wants(edited) == wants(offline)
    and wants(loaded) == wants(offline)
    and List.len(loaded.issues) == 1
    and Str.contains(saved, "Plan a trip")
    and snapshot(loaded) == saved
    and snapshot(update(loaded, 0, "{\"cap\":\"issues\"}")) == saved
}

# --- Cross-app graph export, GraphExplorer & AutoHints (id-ui-widgets) -----

board_graph_records : Model -> Str
board_graph_records = |model| {
    stdio_lines = List.fold(model.stdio_issues, [], |acc, i| {
        subject = "id.issue-board/v1:issue:${i.key}"
        List.concat(acc, [
            "${subject}\ttype\t\"issue\"",
            "${subject}\tref\t${Line.json_quote("issue:${i.key}")}",
            "${subject}\tstatus\t${Line.json_quote(i.status)}",
        ])
    })
    edge_lines = List.map(model.stdio_edges, |e| {
        "id.issue-board/v1:issue:${e.from}\t${e.kind}\t${Line.json_quote("issue:${e.to}")}"
    })
    world_lines = List.fold(model.issues, [], |acc, i| {
        subject = "id.issue-board/v1:issue:${i.key}"
        base = [
            "${subject}\ttype\t\"issue\"",
            "${subject}\tref\t${Line.json_quote("issue:${i.key}")}",
            "${subject}\ttitle\t${Line.json_quote(i.title)}",
            "${subject}\tstatus\t${Line.json_quote(i.status)}",
        ]
        title_refs = List.map(extract_double_bracket_refs(i.title), |r| {
            "${subject}\tlinks_to\t${Line.json_quote(r)}"
        })
        List.concat(acc, List.concat(base, title_refs))
    })
    Str.join_with(List.concat(stdio_lines, List.concat(edge_lines, world_lines)), "\n")
}

board_cross_refs : Model -> List(Str)
board_cross_refs = |model| {
    stdio_refs = List.map(model.stdio_issues, |i| "issue:${i.key}")
    world_refs = List.fold(model.issues, [], |acc, i| {
        List.concat(acc, List.concat(["issue:${i.key}"], extract_double_bracket_refs(i.title)))
    })
    List.concat(stdio_refs, world_refs)
}

explore_board_graph : Model, Str -> Str
explore_board_graph = |model, arg| {
    stdio_nodes = List.map(model.stdio_issues, |i| {
        { id: "issue:${i.key}", kind: "issue", label: "${i.key} [${i.status}]", source_app: "issue-board" }
    })
    world_nodes = List.map(model.issues, |i| {
        { id: "issue:${i.key}", kind: "issue", label: i.title, source_app: "issue-board" }
    })
    nodes = List.concat(stdio_nodes, world_nodes)
    edges = List.map(model.stdio_edges, |e| {
        { from: "issue:${e.from}", to: "issue:${e.to}", relation: e.kind }
    })
    focus = if arg != "" {
        if Str.contains(arg, ":") { arg } else { "issue:${arg}" }
    } else {
        match List.first(nodes) {
            Ok(n) => n.id
            Err(_) => ""
        }
    }
    GraphExplorer.render(GraphExplorer.explore(nodes, edges, focus))
}

board_auto_hints : Model, Str -> Str
board_auto_hints = |model, query| {
    stdio_hints = List.map(model.stdio_issues, |i| {
        { ref: "issue:${i.key}", label: i.key, source: AutoHints.Source.Board, detail: "local ${i.status}" }
    })
    world_hints = List.map(model.issues, |i| {
        { ref: "issue:${i.key}", label: i.title, source: AutoHints.Source.Board, detail: "local ${i.status}" }
    })
    candidates = List.concat(stdio_hints, world_hints)
    suggestion = if Str.contains(query, "[[") {
        AutoHints.suggest(query, candidates, 8)
    } else {
        AutoHints.suggest_query("", query, candidates, 8)
    }
    AutoHints.render_popup(suggestion)
}

## Build a WANTS_PROTOCOL.md §6.2 host request envelope for live graph joins,
## cached/activity/Atlas auto-hints, cross-device activity logs, and Atlas Search.
board_host_wants_json : Str -> Str
board_host_wants_json = |prefix| {
    q = Line.json_quote(prefix)
    "{\"v\":1,\"subscribe\":[\"issues\"],\"requests\":[{\"id\":\"h0\",\"cap\":\"hints.suggest\",\"args\":{\"prefix\":${q},\"kind\":\"issue\",\"limit\":8}},{\"id\":\"g0\",\"cap\":\"graph.query\",\"args\":{\"join\":\"vault_issue\",\"limit\":16}},{\"id\":\"a0\",\"cap\":\"activity.recent\",\"args\":{\"limit\":16}},{\"id\":\"s0\",\"cap\":\"search.atlas\",\"args\":{\"query\":${q},\"limit\":8}}]}"
}

extract_double_bracket_refs : Str -> List(Str)
extract_double_bracket_refs = |text| Primitives.extract_refs(text)

expect {
    m0 = stdio_init(0)
    m1 = stdio_update(m0, "create ID-10")
    m2 = stdio_update(m1, "create ID-11")
    m3 = stdio_update(m2, "link ID-10 blocks ID-11")
    m_exp = stdio_update(m3, "graph export")
    m_explore = stdio_update(m3, "explore ID-10")
    m_hints = stdio_update(m3, "hints [[issue:ID-1")
    hw = board_host_wants_json("ID")
    Str.contains(m_exp.stdio_reply, "id.issue-board/v1:issue:ID-10\tref\t\"issue:ID-10\"")
        and Str.contains(m_exp.stdio_reply, "id.issue-board/v1:issue:ID-10\tblocks\t\"issue:ID-11\"")
        and Str.contains(m_explore.stdio_reply, "--[blocks]--> [[issue:ID-11]]")
        and Str.contains(m_hints.stdio_reply, "[[issue:ID-10]]")
        and Str.contains(m_hints.stdio_reply, "[board]")
        and Str.contains(hw, "\"hints.suggest\"")
        and Str.contains(hw, "\"graph.query\"")
        and Str.contains(hw, "\"activity.recent\"")
        and Str.contains(hw, "\"search.atlas\"")
        and Str.contains(stdio_update(m3, "transclude").stdio_reply, "TRANSCLUDE sha=")
        and Str.contains(stdio_update(m3, "pin ID-10").stdio_reply, "PINNED sha=")
        and Str.contains(records(m3), "\"graph_records\":")
        and Str.contains(records(m3), "id.issue-board/v1:issue:ID-10")
        and stdio_update(m3, "date 2027-01-02").stdio_reply == "OK date 2027-01-02"
        and stdio_update(stdio_update(m3, "date 2027-01-02"), "transclude").stdio_reply != stdio_update(stdio_update(m3, "date 2027-01-03"), "transclude").stdio_reply
        and Str.contains(stdio_update(m3, "transclude @ref(target=\"${VaultApi.note_uri("arch")}\") @ref(target=\"${WorkspacePagesApi.page_uri("p1")}\")").stdio_reply, "[note arch]")
        and Str.contains(stdio_update(m3, "transclude @ref(target=\"${VaultApi.note_uri("arch")}\") @ref(target=\"${WorkspacePagesApi.page_uri("p1")}\")").stdio_reply, "[page p1]")
        and stdio_update(m3, "reset").stdio_reply == "OK reset"
}

board_date_for_seed : U64 -> Str
board_date_for_seed = |seed| {
    day = (seed % 28) + 1
    day_s = if day < 10 { "0${U64.to_str(day)}" } else { U64.to_str(day) }
    "2026-11-${day_s}"
}

board_arg_val : List(Transclude.Arg), Str, Str -> Str
board_arg_val = |args, key, fallback|
    List.fold(args, fallback, |acc, a| if a.key == key { a.value } else { acc })

find_issue_summary : Model, Str -> Str
find_issue_summary = |model, key| {
    from_world = List.fold(model.issues, "", |acc, i| if i.key == key { "${i.key} [${i.status}] ${i.title}" } else { acc })
    if from_world != "" {
        from_world
    } else {
        List.fold(model.stdio_issues, "", |acc, i| if i.key == key { "${i.key} [${i.status}]" } else { acc })
    }
}

resolve_board_refs : Model, Str -> List(Transclude.ResolvedRef)
resolve_board_refs = |model, body|
    match Transclude.parse_directives(body) {
        Err(_) => []
        Ok(dirs) =>
            List.map(dirs, |d| {
                eff_date = board_arg_val(d.args, "date", model.current_date)
                match IssueBoardApi.parse_issue_ref(d.target) {
                    Ok(ikey) => {
                        found = find_issue_summary(model, ikey)
                        content = if found == "" { "[issue ${ikey}]" } else { found }
                        { ref: d.target, target_sha: Transclude.digest_str("${content}|${eff_date}"), args: d.args, content: content }
                    }
                    Err(_) => match IssueBoardApi.parse_board_ref(d.target) {
                        Ok(bid) => {
                            total = List.len(model.issues) + List.len(model.stdio_issues)
                            content = "board:${bid} issues=${U64.to_str(total)}"
                            { ref: d.target, target_sha: Transclude.digest_str("${content}|${eff_date}"), args: d.args, content: content }
                        }
                        Err(_) => match VaultApi.parse_note_ref(d.target) {
                            Ok(nname) => {
                                uri = VaultApi.note_uri(nname)
                                content = "[note ${nname}] (${uri})"
                                { ref: d.target, target_sha: Transclude.digest_str("${uri}|${eff_date}"), args: d.args, content: content }
                            }
                            Err(_) => match WorkspacePagesApi.parse_page_ref(d.target) {
                                Ok(pid) => {
                                    uri = WorkspacePagesApi.page_uri(pid)
                                    content = "[page ${pid}] (${uri})"
                                    { ref: d.target, target_sha: Transclude.digest_str("${uri}|${eff_date}"), args: d.args, content: content }
                                }
                                Err(_) => {
                                    { ref: d.target, target_sha: Transclude.digest_str("${d.target}|${eff_date}"), args: d.args, content: d.target }
                                }
                            }
                        }
                    }
                }
            })
    }

# Oracle (R4.10): OptionalCap runtime refusal suppresses refused capabilities in wants without crashing.
expect {
    m0 = init(1)
    m1 = update(m0, 0, "{\"cap\":\"subscription\",\"spec\":\"issues\",\"ok\":false,\"error\":\"cap_denied\"}")
    m2 = update(m1, 0, "{\"cap\":\"result\",\"id\":\"hints.suggest\",\"ok\":false,\"error\":\"cap_denied\"}")
    m3 = update(m2, 0, "{\"cap\":\"result\",\"id\":\"search.atlas\",\"ok\":false,\"error\":\"cap_denied\"}")
    OptionalCap.is_refused(m1.refused_caps, "issues")
        and !Str.contains(wants(m1), "\"issues\"")
        and !Str.contains(wants(m3), "hints.suggest")
        and !Str.contains(wants(m3), "search.atlas")
        and view(m3) != ""
}

# Oracle (R2.08): current_date persists across snapshot/restore; pin supports multi-arg @ref and [[issue:...]].
expect {
    m0 = init(0)
    m_dated = stdio_update(m0, "date 2027-01-02")
    restored = restore(snapshot(m_dated))
    m_pin_multi = stdio_update(m_dated, "pin @ref(target=\"${IssueBoardApi.issue_uri("ID-10")}\", scope=\"sprint\", mode=\"full\")")
    m_pin_wiki = stdio_update(m_dated, "pin [[issue:ID-10]]")
    restored.current_date == "2027-01-02"
        and !Str.contains(snapshot(m0), "\"current_date\"")
        and Str.contains(m_pin_multi.stdio_reply, "PINNED sha=")
        and Str.contains(m_pin_multi.stdio_reply, "sha=")
        and Str.contains(m_pin_wiki.stdio_reply, "PINNED sha=")
        and Str.contains(m_pin_wiki.stdio_reply, "id.issue-board/v1:issue:ID-10")
}



# Exercise the browser submit envelope, including stale forms and a reverse
# parent edge against an existing blocker. Only accepted writes are audited.
expect {
    a = update(init(1), 1, "{\"kind\":\"Create\",\"id\":1}")
    b = update(a, 1, "{\"kind\":\"Create\",\"id\":2}")
    moved = update(b, 1, "{\"kind\":\"Move\",\"id\":2,\"status\":\"todo\"}")
    labeled = update(moved, 1, "{\"kind\":\"submit\",\"form_id\":\"add_label-2\",\"action_id\":\"add_label\",\"values\":{\"add_label\":\"synthetic\"}}")
    linked = update(labeled, 1, "{\"kind\":\"submit\",\"form_id\":\"link-2\",\"action_id\":\"link\",\"values\":{\"relation\":\"blocks\",\"target\":\"1\"}}")
    restored = restore(snapshot(linked))
    stale = update(restored, 1, "{\"kind\":\"submit\",\"form_id\":\"priority-2\",\"action_id\":\"priority\",\"values\":{\"priority\":\"high\"}}")
    reverse = update(stale, 1, "{\"kind\":\"submit\",\"form_id\":\"link-1\",\"action_id\":\"link\",\"values\":{\"relation\":\"parent\",\"target\":\"2\"}}")
    intact = match find_issue(reverse.issues, 2) {
        Ok(i) => i.labels == ["synthetic"] and i.status == "todo" and i.priority == "medium"
        Err(_) => Bool.False
    }
    intact and stale.outcome == "refused" and reverse.outcome == "refused-cycle"
    and reverse.audit_count == 5 and List.len(reverse.dag_edges) == 1
}
