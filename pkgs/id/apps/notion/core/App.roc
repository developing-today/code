import lib.Line
import lib.RocJson
import lib.Ui
import layout.Layout

## Notion Workspace & Structured Database Pages.
##
## Features:
## - Hierarchical workspace pages with typed content blocks (`heading`, `todo`,
##   `bullet`, `text`).
## - Structured typed database rows with status filtering and numeric rollup.
## - Idempotent markdown/external-ID import (deduplicating by `external_id`).
## - Composable `id-layout` sidebar + workspace canvas adapting across breakpoints.
## - Escape-free `roc-stdio` line protocol (`page`, `block`, `row`, `filter`, `import`, `list`, `quit`).

Block : {
    kind : Str,
    text : Str,
}

Page : {
    id : Str,
    external_id : Str,
    title : Str,
    policy : Str,
    blocks : List(Block),
}

DbRow : {
    id : Str,
    title : Str,
    status : Str,
    points : U64,
}

Model : {
    pages : List(Page),
    active_page : Str,
    rows : List(DbRow),
    filter_status : Str,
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
    pages: [],
    active_page: "",
    rows: [],
    filter_status: "",
    events: 0,
    last_participant: 0,
    last_payload: "",
    outcome: "init",
    stdio_reply: "READY notion",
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
    if kind == "CreatePage" or kind == "page" {
        title = str_field(doc, "title")
        ext_id = str_field(doc, "external_id")
        pol = str_field(doc, "policy")
        add_page_idempotent(model, ext_id, if title == "" { "Untitled" } else { title }, if pol == "private" { "private" } else { "public" }, [])
    } else if kind == "OpenPage" or kind == "open" {
        open_page(model, str_field(doc, "page_id"))
    } else if kind == "AddBlock" or kind == "block" {
        pid_str = str_field(doc, "page_id")
        target_id = if pid_str == "" { model.active_page } else { pid_str }
        bkind = normalize_block_kind(str_field(doc, "block_kind"))
        btext = str_field(doc, "text")
        add_block(model, target_id, { kind: bkind, text: btext })
    } else if kind == "AddRow" or kind == "row" {
        title = str_field(doc, "title")
        status = str_field(doc, "status")
        pts = u64_field(doc, "points")
        add_row(model, title, if status == "" { "open" } else { status }, pts)
    } else if kind == "Filter" or kind == "filter" {
        { ..model, filter_status: str_field(doc, "status"), outcome: "filtered" }
    } else if kind == "ImportMarkdown" or kind == "import_md" {
        title = str_field(doc, "title")
        ext_id = str_field(doc, "external_id")
        md = str_field(doc, "markdown")
        blocks = parse_md_blocks(md)
        add_page_idempotent(model, ext_id, if title == "" { "Imported" } else { title }, "public", blocks)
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
    match cmd.command {
        "" => model
        "quit" => { ..model, outcome: "quit", stdio_reply: "BYE" }
        "page" => {
            title = tail_after_first_space(cmd.raw)
            if title == "" {
                { ..model, outcome: "bad_args", stdio_reply: "ERR: missing_title" }
            } else {
                next_id = "p${U64.to_str(List.len(model.pages) + 1)}"
                p = { id: next_id, external_id: "", title: title, policy: "public", blocks: [] }
                {
                    ..model,
                    pages: List.append(model.pages, p),
                    active_page: next_id,
                    outcome: "created",
                    stdio_reply: "PAGE_CREATED id=${next_id} title=${title}",
                }
            }
        }
        "open" => {
            id = first_word_of(tail_after_first_space(cmd.raw))
            if id == "" {
                { ..model, outcome: "bad_args", stdio_reply: "ERR: usage open <page_id>" }
            } else {
                opened = open_page(model, id)
                if opened.outcome == "page-opened" {
                    { ..opened, stdio_reply: "PAGE_OPENED id=${id}" }
                } else {
                    { ..opened, stdio_reply: "ERR: page_not_found" }
                }
            }
        }
        "block" => {
            rest = tail_after_first_space(cmd.raw)
            sp1 = split_first_word(rest)
            sp2 = split_first_word(sp1.rest)
            if sp1.first == "" or sp2.first == "" {
                { ..model, outcome: "bad_args", stdio_reply: "ERR: usage block <page_id> <kind> <text>" }
            } else {
                m1 = add_block(model, sp1.first, { kind: normalize_block_kind(sp2.first), text: sp2.rest })
                if m1.outcome == "block-added" {
                    { ..m1, stdio_reply: "BLOCK_ADDED page=${sp1.first}" }
                } else {
                    { ..m1, stdio_reply: "ERR: page_not_found" }
                }
            }
        }
        "row" => {
            rest = tail_after_first_space(cmd.raw)
            sp1 = split_first_word(rest)
            sp2 = split_first_word(sp1.rest)
            pts = match U64.from_str(first_word_of(sp2.rest)) {
                Ok(n) => n
                Err(_) => 0
            }
            if sp1.first == "" {
                { ..model, outcome: "bad_args", stdio_reply: "ERR: usage row <title> <status> <points>" }
            } else {
                st = if sp2.first == "" { "open" } else { sp2.first }
                m1 = add_row(model, sp1.first, st, pts)
                { ..m1, stdio_reply: "ROW_ADDED count=${U64.to_str(List.len(m1.rows))}" }
            }
        }
        "filter" => {
            st = first_word_of(tail_after_first_space(cmd.raw))
            m1 = { ..model, filter_status: st, outcome: "filtered" }
            matched = filtered_rows(m1.rows, st)
            total = rollup_points(matched)
            { ..m1, stdio_reply: "FILTER status=${st} matched=${U64.to_str(List.len(matched))} rollup=${U64.to_str(total)}" }
        }
        "import" => {
            rest = tail_after_first_space(cmd.raw)
            sp = split_first_word(rest)
            if sp.first == "" {
                { ..model, outcome: "bad_args", stdio_reply: "ERR: usage import <external_id> <markdown>" }
            } else {
                blocks = parse_md_blocks(sp.rest)
                m1 = add_page_idempotent(model, sp.first, sp.first, "public", blocks)
                { ..m1, stdio_reply: "IMPORTED id=${sp.first} pages=${U64.to_str(List.len(m1.pages))}" }
            }
        }
        "list" => {
            { ..model, outcome: "listed", stdio_reply: "PAGES count=${U64.to_str(List.len(model.pages))}" }
        }
        "help" => {
            ..model,
            outcome: "help",
            stdio_reply: "COMMANDS: page <title> | open <page_id> | block <id> <kind> <text> | row <title> <status> <pts> | filter <status> | import <ext_id> <md> | list | quit",
        }
        _ => { ..model, outcome: "unknown", stdio_reply: "ERR: unknown_command" }
    }
}

# --- Domain operations -----------------------------------------------------

add_page_idempotent : Model, Str, Str, Str, List(Block) -> Model
add_page_idempotent = |model, ext_id, title, policy, blocks| {
    if ext_id != "" and List.any(model.pages, |p| p.external_id == ext_id) {
        { ..model, outcome: "idempotent-skip" }
    } else {
        next_id = "p${U64.to_str(List.len(model.pages) + 1)}"
        entry = { id: next_id, external_id: ext_id, title: title, policy: policy, blocks: blocks }
        { ..model, pages: List.append(model.pages, entry), active_page: next_id, outcome: "created" }
    }
}

open_page : Model, Str -> Model
open_page = |model, id|
    if id != "" and List.any(model.pages, |p| p.id == id) {
        { ..model, active_page: id, outcome: "page-opened" }
    } else {
        { ..model, outcome: "page-not-found" }
    }

add_block : Model, Str, Block -> Model
add_block = |model, page_id, blk| {
    if List.any(model.pages, |p| p.id == page_id) {
        pages = List.map(model.pages, |p| {
            if p.id == page_id {
                { ..p, blocks: List.append(p.blocks, blk) }
            } else {
                p
            }
        })
        { ..model, pages: pages, outcome: "block-added" }
    } else {
        { ..model, outcome: "page-not-found" }
    }
}

add_row : Model, Str, Str, U64 -> Model
add_row = |model, title, status, points| {
    rid = "r${U64.to_str(List.len(model.rows) + 1)}"
    { ..model, rows: List.append(model.rows, { id: rid, title: title, status: status, points: points }), outcome: "row-added" }
}

filtered_rows : List(DbRow), Str -> List(DbRow)
filtered_rows = |rows, status|
    if status == "" {
        rows
    } else {
        List.keep_if(rows, |r| r.status == status)
    }

rollup_points : List(DbRow) -> U64
rollup_points = |rows| List.fold(rows, 0, |acc, r| acc + r.points)

normalize_block_kind : Str -> Str
normalize_block_kind = |k| match k {
    "heading" => "heading"
    "todo" => "todo"
    "bullet" => "bullet"
    _ => "text"
}

## Parse newline-separated markdown lines into typed blocks without Str.split_on.
parse_md_blocks : Str -> List(Block)
parse_md_blocks = |md| {
    lines = Line.split_newlines_bytes(Str.to_utf8(md))
    List.fold(lines, [], |acc, lbytes| {
        s = bytes_to_str(lbytes)
        if s == "" {
            acc
        } else if Str.starts_with(s, "# ") {
            List.append(acc, { kind: "heading", text: tail_after_first_space(s) })
        } else if Str.starts_with(s, "- [ ] ") or Str.starts_with(s, "[ ] ") {
            List.append(acc, { kind: "todo", text: s })
        } else if Str.starts_with(s, "- ") {
            List.append(acc, { kind: "bullet", text: tail_after_first_space(s) })
        } else {
            List.append(acc, { kind: "text", text: s })
        }
    })
}

# --- Composable id-layout & Semantic UI view -------------------------------

workspace_layout_tree = Layout.preset_side_panel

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
    slots = Layout.collect_slots(workspace_layout_tree)

    page_items = if List.is_empty(model.pages) {
        [Ui.item_text("(no pages)")]
    } else {
        List.map(model.pages, |p| {
            mark = if p.id == model.active_page { "* " } else { "  " }
            Ui.item_text("${mark}${p.id}: ${p.title}")
        })
    }
    sidebar_node = Ui.sidebar("Workspace", [
        Ui.heading(2, "Pages (${U64.to_str(List.len(model.pages))})"),
        Ui.list("unordered", page_items),
    ])

    active_blocks = match List.find_first(model.pages, |p| p.id == model.active_page) {
        Ok(p) => List.map(p.blocks, |b| Ui.text("[${b.kind}] ${b.text}"))
        Err(_) => [Ui.text("Create a page or add rows to the workspace database.")]
    }

    matched = filtered_rows(model.rows, model.filter_status)
    rollup = rollup_points(matched)
    header_row = Ui.row([Ui.header_cell("ID"), Ui.header_cell("Title"), Ui.header_cell("Status"), Ui.header_cell("Points")])
    data_rows = List.map(matched, |r| Ui.row([
        Ui.data_cell(r.id),
        Ui.data_cell(r.title),
        Ui.data_cell(r.status),
        Ui.data_cell(U64.to_str(r.points)),
    ]))
    db_table = Ui.table("Database (rollup=${U64.to_str(rollup)})", List.concat([header_row], data_rows))

    canvas = Ui.panel("Workspace Page ${model.active_page}", List.concat(active_blocks, [db_table]))

    body = match bp {
        SM => Ui.section("Notion Compact", [canvas, sidebar_node])
        _ => Ui.split("h", [25, 75], [sidebar_node, canvas])
    }
    status = Ui.status_bar_text(
        "notion",
        "pages=${U64.to_str(List.len(model.pages))} rows=${U64.to_str(List.len(matched))} rollup=${U64.to_str(rollup)} panes=${U64.to_str(List.len(slots))} bp=${bp_str}",
    )
    doc = Ui.doc(
        "Notion Workspace",
        Ui.document([Ui.page("Notion Workspace", [body, status])]),
        [Ui.action("new_page", "page", "New Page"), Ui.action("add_row", "row", "Add Row")],
    )
    Ui.render_json(doc)
}

# --- Records, Wants, Snapshot / Restore ------------------------------------

wants : Model -> Str
wants = |_model| "{\"v\":1,\"subscribe\":[\"notes\"],\"requests\":[]}"

records : Model -> Str
records = |model| {
    matched = filtered_rows(model.rows, model.filter_status)
    rollup = rollup_points(matched)
    pages_j = Str.join_with(List.map(model.pages, encode_page), ",")
    rows_j = Str.join_with(List.map(matched, encode_row), ",")
    "{\"app_id\":\"notion\",\"events\":${U64.to_str(model.events)},\"last_participant\":${U64.to_str(model.last_participant)},\"last_payload\":${Line.json_quote(model.last_payload)},\"active_page\":${Line.json_quote(model.active_page)},\"filter_status\":${Line.json_quote(model.filter_status)},\"rollup_total\":${U64.to_str(rollup)},\"outcome\":${Line.json_quote(model.outcome)},\"pages\":[${pages_j}],\"rows\":[${rows_j}]}"
}

encode_block : Block -> Str
encode_block = |b| "{\"kind\":${Line.json_quote(b.kind)},\"text\":${Line.json_quote(b.text)}}"

encode_page : Page -> Str
encode_page = |p| {
    blks = Str.join_with(List.map(p.blocks, encode_block), ",")
    "{\"id\":${Line.json_quote(p.id)},\"external_id\":${Line.json_quote(p.external_id)},\"title\":${Line.json_quote(p.title)},\"policy\":${Line.json_quote(p.policy)},\"blocks\":[${blks}]}"
}

encode_row : DbRow -> Str
encode_row = |r| {
    "{\"id\":${Line.json_quote(r.id)},\"title\":${Line.json_quote(r.title)},\"status\":${Line.json_quote(r.status)},\"points\":${U64.to_str(r.points)}}"
}

snapshot : Model -> Str
snapshot = |model| {
    pages_j = Str.join_with(List.map(model.pages, encode_page), ",")
    rows_j = Str.join_with(List.map(model.rows, encode_row), ",")
    "{\"v\":\"NOT1\",\"events\":${U64.to_str(model.events)},\"lp\":${U64.to_str(model.last_participant)},\"pl\":${Line.json_quote(model.last_payload)},\"active\":${Line.json_quote(model.active_page)},\"filter\":${Line.json_quote(model.filter_status)},\"outcome\":${Line.json_quote(model.outcome)},\"pages\":[${pages_j}],\"rows\":[${rows_j}]}"
}

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) =>
        if str_field(doc, "v") != "NOT1" {
            init(0)
        } else {
            pages = List.map(arr_field(doc, "pages"), |item| {
                id: str_field(item, "id"),
                external_id: str_field(item, "external_id"),
                title: str_field(item, "title"),
                policy: str_field(item, "policy"),
                blocks: List.map(arr_field(item, "blocks"), |b| {
                    kind: str_field(b, "kind"),
                    text: str_field(b, "text"),
                }),
            })
            rows = List.map(arr_field(doc, "rows"), |item| {
                id: str_field(item, "id"),
                title: str_field(item, "title"),
                status: str_field(item, "status"),
                points: u64_field(item, "points"),
            })
            {
                pages: pages,
                active_page: str_field(doc, "active"),
                rows: rows,
                filter_status: str_field(doc, "filter"),
                events: u64_field(doc, "events"),
                last_participant: u64_field(doc, "lp"),
                last_payload: str_field(doc, "pl"),
                outcome: str_field(doc, "outcome"),
                stdio_reply: "READY notion",
            }
        }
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
    if i2 >= len {
        ""
    } else {
        bytes_to_str(List.sublist(bytes, { start: i2, len: len - i2 }))
    }
}

first_word_of : Str -> Str
first_word_of = |s| split_first_word(s).first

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

clamp_u32 : U64, U32 -> U32
clamp_u32 = |n, fallback|
    if n == 0 { fallback } else if n > 65535 { 65535.U32 } else { n.to_u32_wrap() }

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| List.get(bytes, idx) ?? 0

bytes_to_str : List(U8) -> Str
bytes_to_str = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

# --- Expect tests ----------------------------------------------------------

expect {
    m0 = stdio_init(0)
    m1 = stdio_update(m0, "page Architecture Spec")
    m2 = stdio_update(m1, "list")
    stdio_view(m1) == "PAGE_CREATED id=p1 title=Architecture Spec" and stdio_view(m2) == "PAGES count=1"
}

expect {
    m0 = update(init(0), 1, "{\"kind\":\"AddRow\",\"title\":\"Alpha\",\"status\":\"open\",\"points\":3}")
    m1 = update(m0, 1, "{\"kind\":\"AddRow\",\"title\":\"Beta\",\"status\":\"open\",\"points\":5}")
    m2 = update(m1, 1, "{\"kind\":\"AddRow\",\"title\":\"Done\",\"status\":\"done\",\"points\":8}")
    m3 = update(m2, 1, "{\"kind\":\"Filter\",\"status\":\"open\"}")
    rollup_points(filtered_rows(m3.rows, m3.filter_status)) == 8
}

expect {
    cmd = "{\"kind\":\"ImportMarkdown\",\"external_id\":\"ext-1\",\"title\":\"Home\",\"markdown\":\"# Welcome\\n- item\"}"
    m1 = update(init(0), 1, cmd)
    m2 = update(m1, 1, cmd)
    List.len(m1.pages) == 1 and List.len(m2.pages) == 1 and m2.outcome == "idempotent-skip"
}

expect {
    m1 = update(init(0), 1, "page Spec")
    restored = restore(snapshot(m1))
    List.len(restored.pages) == 1 and restore("broken").events == 0
}

expect {
    empty = init(0)
    no_active = update(empty, 1, "{\"kind\":\"AddBlock\",\"text\":\"no page yet\"}")
    page = stdio_update(empty, "page Inbox")
    bad_line = stdio_update(page, "block nowhere todo missing from line")
    bad_json = update(page, 1, "{\"kind\":\"AddBlock\",\"page_id\":\"nowhere\",\"text\":\"missing from JSON\"}")
    active = update(page, 1, "{\"kind\":\"AddBlock\",\"text\":\"saved in Inbox\"}")
    valid_line = stdio_update(active, "block p1 todo saved in Inbox too")
    no_active.outcome == "page-not-found" and no_active.pages == empty.pages
    and bad_line.outcome == "page-not-found" and bad_line.pages == page.pages
    and bad_line.stdio_reply == "ERR: page_not_found"
    and bad_json.outcome == "page-not-found" and bad_json.pages == page.pages
    and active.outcome == "block-added" and List.len(active.pages) == 1
    and valid_line.stdio_reply == "BLOCK_ADDED page=p1"
    and List.map(valid_line.pages, |p| List.map(p.blocks, |b| b.text)) == [["saved in Inbox", "saved in Inbox too"]]
}

expect {
    first = stdio_update(init(0), "page Inbox")
    filled_first = stdio_update(first, "block p1 text first-page-content")
    second = stdio_update(filled_first, "page Archive")
    filled_second = stdio_update(second, "block p2 text second-page-content")
    invalid = stdio_update(filled_second, "open p99")
    reopened = stdio_update(invalid, "open p1")
    appended = update(reopened, 1, "{\"kind\":\"AddBlock\",\"text\":\"after-reopen-content\"}")
    back = update(appended, 1, "{\"kind\":\"OpenPage\",\"page_id\":\"p2\"}")
    invalid.active_page == "p2" and invalid.stdio_reply == "ERR: page_not_found"
    and reopened.active_page == "p1" and reopened.pages == filled_second.pages
    and reopened.stdio_reply == "PAGE_OPENED id=p1"
    and Str.contains(view(appended), "first-page-content")
    and Str.contains(view(appended), "after-reopen-content")
    and !Str.contains(view(appended), "second-page-content")
    and back.active_page == "p2" and back.pages == appended.pages
    and Str.contains(view(back), "second-page-content")
    and !Str.contains(view(back), "after-reopen-content")
    and restore(snapshot(appended)).active_page == "p1"
}
