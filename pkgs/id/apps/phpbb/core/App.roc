import lib.Line
import lib.RocJson
import lib.Ui

## phpBB Forums & Bulletin Boards.
##
## Features:
## - Nested boards/sub-boards, topics, threaded replies capped at display depth <= 32.
## - Tombstone moderation (`hide`, `pin`, `lock`) with append-only audit log and
##   non-renumbering post numbers (#13096).
## - Polls with multi-option vote tallying.
## - Data-only theme validation (rejecting executable HTML/script payloads).
## - `app_result` stream compatibility (`score`, `completion`, `match`).
## - Native Semantic JSON v1 (`Ui.render_json`) and escape-free `roc-stdio` CLI.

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
    stdio_reply: "READY phpbb boards=1 theme=default",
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
    if pid == 0 {
        base
    } else {
        match RocJson.decode(ev) {
            Ok(doc) => apply_json_cmd(base, doc)
            Err(_) => apply_line_cmd(base, ev)
        }
    }
}

apply_json_cmd : Model, RocJson -> Model
apply_json_cmd = |model, doc| {
    kind = str_field(doc, "kind")
    if kind == "board" or kind == "CreateBoard" {
        id = str_field(doc, "id")
        name = str_field(doc, "name")
        parent = str_field(doc, "parent")
        if id == "" {
            { ..model, outcome: "bad_args" }
        } else {
            b = { id: id, name: if name == "" { id } else { name }, parent: parent }
            { ..model, boards: List.append(model.boards, b), outcome: "board-created" }
        }
    } else if kind == "topic" or kind == "CreateTopic" {
        create_topic(
            model,
            str_field(doc, "id"),
            str_field(doc, "board"),
            str_field(doc, "author"),
            str_field(doc, "title"),
            str_field(doc, "body"),
        )
    } else if kind == "post" or kind == "reply" or kind == "Reply" {
        add_post(
            model,
            str_field(doc, "id"),
            str_field(doc, "topic_id"),
            str_field(doc, "parent_ref"),
            str_field(doc, "author"),
            str_field(doc, "body"),
        )
    } else if kind == "poll" or kind == "CreatePoll" {
        tid = str_field(doc, "topic_id")
        q = str_field(doc, "question")
        opts = List.map(arr_field(doc, "options"), |v| { label: as_str_or_empty(v), votes: 0 })
        pid_str = "poll-${U64.to_str(List.len(model.polls) + 1)}"
        { ..model, polls: List.append(model.polls, { id: pid_str, topic_id: tid, question: q, options: opts }), outcome: "poll-created" }
    } else if kind == "vote" or kind == "Vote" {
        vote_poll(model, str_field(doc, "poll_id"), u64_field(doc, "option"))
    } else if kind == "moderate" or kind == "Moderate" {
        moderate(model, str_field(doc, "topic_id"), str_field(doc, "post_id"), str_field(doc, "action"), str_field(doc, "moderator"), str_field(doc, "role"))
    } else if kind == "theme" or kind == "SetTheme" {
        set_theme(model, str_field(doc, "name"), str_field(doc, "tokens"))
    } else if kind == "app_result" {
        add_app_result(model, str_field(doc, "id"), str_field(doc, "app_id"), str_field(doc, "result_kind"), str_field(doc, "summary"), bool_field(doc, "attested"))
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
    match cmd.command {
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
            sp = split_first_word(rest)
            if sp.first == "" {
                { ..model, stdio_reply: "ERR: usage topic <board> <title>" }
            } else {
                m1 = create_topic(model, "", sp.first, "guest", sp.rest, sp.rest)
                { ..m1, stdio_reply: "TOPIC_CREATED count=${U64.to_str(List.len(m1.topics))}" }
            }
        }
        "reply" => {
            rest = tail_after_first_space(cmd.raw)
            sp = split_first_word(rest)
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
            stdio_reply: "COMMANDS: board <id> [parent] | topic <board> <title> | reply <topic_id> <body> | hide <topic_id> <post_id> | theme <name> | list | quit",
        }
        _ => { ..model, stdio_reply: "ERR: unknown_command" }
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
    doc = Ui.doc(
        "phpBB Forums",
        Ui.document([
            Ui.page("phpBB Forums", [
                Ui.nav("Boards", board_links),
                Ui.section("Topics", [Ui.table("Topics", List.concat([header], topic_rows))]),
                Ui.section("Recent Replies", [Ui.list("unordered", post_items)]),
                Ui.form("create_topic", [
                    Ui.field("text", "Title", "title", ""),
                    Ui.field("text", "Body", "body", ""),
                    Ui.button("post_topic", "Post Topic"),
                ]),
                Ui.status_bar_text(
                    "phpbb",
                    "theme=${model.active_theme} boards=${U64.to_str(List.len(model.boards))} topics=${U64.to_str(List.len(model.topics))} audit=${U64.to_str(List.len(model.audit_log))}",
                ),
            ]),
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
    "{\"v\":\"BB1\",\"events\":${U64.to_str(model.events)},\"lp\":${U64.to_str(model.last_participant)},\"pl\":${Line.json_quote(model.last_payload)},\"theme\":${Line.json_quote(model.active_theme)},\"outcome\":${Line.json_quote(model.outcome)},\"boards\":[${b_j}],\"topics\":[${t_j}],\"posts\":[${p_j}],\"audit_log\":[${a_j}],\"app_results\":[${ar_j}]}"
}

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) =>
        if str_field(doc, "v") != "BB1" {
            init(0)
        } else {
            boards = List.map(arr_field(doc, "boards"), |i| { id: str_field(i, "id"), name: str_field(i, "name"), parent: str_field(i, "parent") })
            topics = List.map(arr_field(doc, "topics"), |i| {
                id: str_field(i, "id"),
                board: str_field(i, "board"),
                author: str_field(i, "author"),
                title: str_field(i, "title"),
                body: str_field(i, "body"),
                pinned: bool_field(i, "pinned"),
                locked: bool_field(i, "locked"),
                post_seq: u64_field(i, "post_seq"),
            })
            posts = List.map(arr_field(doc, "posts"), |i| {
                id: str_field(i, "id"),
                topic_id: str_field(i, "topic_id"),
                post_number: u64_field(i, "post_number"),
                parent_ref: str_field(i, "parent_ref"),
                depth: u64_field(i, "display_depth"),
                author: str_field(i, "author"),
                body: str_field(i, "body"),
                hidden: bool_field(i, "hidden"),
            })
            audits = List.map(arr_field(doc, "audit_log"), |i| {
                seq: u64_field(i, "seq"),
                topic_id: str_field(i, "topic_id"),
                post_id: str_field(i, "post_id"),
                action: str_field(i, "action"),
                moderator: str_field(i, "moderator"),
            })
            ars = List.map(arr_field(doc, "app_results"), |i| {
                id: str_field(i, "id"),
                app_id: str_field(i, "app_id"),
                result_kind: str_field(i, "result_kind"),
                summary: str_field(i, "summary"),
                badge: str_field(i, "badge"),
            })
            {
                boards: if List.is_empty(boards) { init(0).boards } else { boards },
                topics: topics,
                posts: posts,
                polls: [],
                active_theme: str_field(doc, "theme"),
                audit_log: audits,
                app_results: ars,
                events: u64_field(doc, "events"),
                last_participant: u64_field(doc, "lp"),
                last_payload: str_field(doc, "pl"),
                outcome: str_field(doc, "outcome"),
                stdio_reply: "READY phpbb",
            }
        }
}

# --- Shared helpers --------------------------------------------------------

bool_str : Bool -> Str
bool_str = |b| if b { "true" } else { "false" }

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

bool_field : RocJson, Str -> Bool
bool_field = |val, key| match RocJson.as_bool(field(val, key)) {
    Ok(b) => b
    Err(_) => Bool.False
}

u64_field : RocJson, Str -> U64
u64_field = |val, key| match RocJson.as_number(field(val, key)) {
    Ok(s) => match U64.from_str(s) {
        Ok(n) => n
        Err(_) => 0
    }
    Err(_) => 0
}

arr_field : RocJson, Str -> List(RocJson)
arr_field = |val, key| match RocJson.as_array(field(val, key)) {
    Ok(xs) => xs
    Err(_) => []
}

tail_after_first_space : Str -> Str
tail_after_first_space = |s| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    i0 = skip_spaces(bytes, 0, len)
    i1 = skip_non_spaces(bytes, i0, len)
    i2 = skip_spaces(bytes, i1, len)
    if i2 >= len { "" } else { bytes_to_str(List.sublist(bytes, { start: i2, len: len - i2 })) }
}

split_first_word : Str -> { first : Str, rest : Str }
split_first_word = |s| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    i0 = skip_spaces(bytes, 0, len)
    i1 = skip_non_spaces(bytes, i0, len)
    first = if i1 > i0 { bytes_to_str(List.sublist(bytes, { start: i0, len: i1 - i0 })) } else { "" }
    i2 = skip_spaces(bytes, i1, len)
    rest = if i2 < len { bytes_to_str(List.sublist(bytes, { start: i2, len: len - i2 })) } else { "" }
    { first: first, rest: rest }
}

skip_spaces : List(U8), U64, U64 -> U64
skip_spaces = |bytes, idx, len|
    if idx >= len { len } else if byte_at(bytes, idx) == 32 { skip_spaces(bytes, idx + 1, len) } else { idx }

skip_non_spaces : List(U8), U64, U64 -> U64
skip_non_spaces = |bytes, idx, len|
    if idx >= len { len } else if byte_at(bytes, idx) != 32 { skip_non_spaces(bytes, idx + 1, len) } else { idx }

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| List.get(bytes, idx) ?? 0

bytes_to_str : List(U8) -> Str
bytes_to_str = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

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
