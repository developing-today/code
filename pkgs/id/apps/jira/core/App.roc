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
            Err(_) => { ..model, outcome: "refused" }
            Ok(doc) => apply_json_cmd(model, pid, doc)
        }
    }

apply_json_cmd : Model, U64, RocJson -> Model
apply_json_cmd = |model, pid, doc| {
    kind = str_field(doc, "kind")
    if kind == "Create" {
        id = u64_field(doc, "id")
        if id == 0 {
            { ..model, outcome: "refused" }
        } else if has_issue(model.issues, id) {
            { ..model, outcome: "already-exists" }
        } else {
            title_raw = str_field(doc, "title")
            prio_raw = str_field(doc, "priority")
            sprint = str_field(doc, "sprint")
            labels = List.map(arr_field(doc, "labels"), as_str_or_empty)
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
        next_st = str_field(doc, "status")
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
        link_type = str_field(doc, "type")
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
        role = str_field(doc, "role")
        if role == "viewer" or pid == 2 {
            { ..model, outcome: "cap_denied" }
        } else {
            id = u64_field(doc, "id")
            if !has_issue(model.issues, id) {
                { ..model, outcome: "refused" }
            } else {
                new_title = str_field(doc, "title")
                new_prio = str_field(doc, "priority")
                new_sprint = str_field(doc, "sprint")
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
        { ..model, sprint_filter: str_field(doc, "sprint"), outcome: "filtered" }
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
        "quit" => { ..model, stdio_reply: "BYE" }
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
        "help" => {
            ..model,
            stdio_reply: "COMMANDS: create <key> | move <key> <status> | link <from> <type> <to> | board | quit",
        }
        _ => { ..model, stdio_reply: "ERR: unknown_command" }
    }
}

stdio_view : Model -> Str
stdio_view = |model| Line.format_line(model.stdio_reply)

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
        Ui.document([Ui.page("Jira Tracker", [body, status])]),
        [Ui.action("create", "create_issue", "Create Issue")],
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
    "{\"v\":\"JIR1\",\"issues\":[${issues_j}],\"dag_edges\":[${hard_j}],\"soft_links\":[${soft_j}],\"audit_count\":${U64.to_str(model.audit_count)},\"outcome\":${Line.json_quote(model.outcome)},\"sprint_filter\":${Line.json_quote(model.sprint_filter)}}"
}

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) =>
        if str_field(doc, "v") != "JIR1" {
            init(0)
        } else {
            issues = List.map(arr_field(doc, "issues"), |item| {
                id: u64_field(item, "id"),
                key: str_field(item, "key"),
                title: str_field(item, "title"),
                status: str_field(item, "status"),
                priority: str_field(item, "priority"),
                sprint: str_field(item, "sprint"),
                labels: List.map(arr_field(item, "labels"), as_str_or_empty),
            })
            hard = List.map(arr_field(doc, "dag_edges"), decode_edge)
            soft = List.map(arr_field(doc, "soft_links"), decode_edge)
            {
                issues: issues,
                dag_edges: hard,
                soft_links: soft,
                audit_count: u64_field(doc, "audit_count"),
                outcome: str_field(doc, "outcome"),
                sprint_filter: str_field(doc, "sprint_filter"),
                stdio_issues: [],
                stdio_edges: [],
                stdio_reply: "READY jira",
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

field : RocJson, Str -> RocJson
field = |val, key| match RocJson.get(val, key) {
    Ok(found) => found
    Err(_) => RocJson.Null
}

str_field : RocJson, Str -> Str
str_field = |val, key| match RocJson.as_string(field(val, key)) {
    Ok(s) => s
    Err(_) => ""
}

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
u64_field = |val, key| as_u64(field(val, key))

arr_field : RocJson, Str -> List(RocJson)
arr_field = |val, key| match RocJson.as_array(field(val, key)) {
    Ok(xs) => xs
    Err(_) => []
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
