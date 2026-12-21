import lib.Line
import lib.RocJson
import lib.Ui
import layout.Layout

## Vault / Zettelkasten / Wiki.
##
## Features:
## - Notes with verbatim YAML frontmatter extraction (leading `---\n...\n---`
##   only; mid-document or unclosed `---` stays ordinary markdown).
## - `[[wikilinks]]` parser and derived backlink + graph edge index.
## - Composable 3-pane `id-layout` (`multi_side_panel`: vault tree, editor,
##   backlinks/graph) adapting across XL/LG/MD/SM viewports.
## - Lossless UTF-8 `last_payload` and full state `snapshot`/`restore` totality.
## - Escape-free `roc-stdio` line protocol (`note`, `get`, `backlinks`, `graph [export]`, `list`, `quit`).

Note : {
    name : Str,
    content : Str,
    frontmatter : Str,
    links : List(Str),
    policy : Str,
}

Model : {
    notes : List(Note),
    active_note : Str,
    events : U64,
    last_participant : U64,
    last_payload : Str,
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
    notes: [],
    active_note: "",
    events: 0,
    last_participant: 0,
    last_payload: "",
    stdio_reply: "READY Vault",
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
            Err(_) => apply_raw_note_or_cmd(base, ev)
        }
    }
}

apply_json_cmd : Model, RocJson -> Model
apply_json_cmd = |model, doc| {
    kind = str_field(doc, "kind")
    if kind == "SaveNote" or kind == "save" {
        name = str_field(doc, "name")
        content = str_field(doc, "content")
        pol = str_field(doc, "policy")
        note_name = if name == "" { free_note_name(model.notes, List.len(model.notes) + 1) } else { name }
        policy = if pol == "private" { "private" } else { "public" }
        save_note(model, note_name, content, policy)
    } else if kind == "Select" or kind == "open" {
        name = str_field(doc, "name")
        if has_note(model.notes, name) {
            { ..model, active_note: name }
        } else {
            model
        }
    } else {
        model
    }
}

apply_raw_note_or_cmd : Model, Str -> Model
apply_raw_note_or_cmd = |model, ev| {
    note_name = if model.active_note == "" { free_note_name(model.notes, 1) } else { model.active_note }
    save_note(model, note_name, ev, "public")
}

# --- Stdio update / view ---------------------------------------------------

stdio_update : Model, Str -> Model
stdio_update = |model, raw_line| {
    cmd = Line.parse_line(raw_line)
    match cmd.command {
        "" => model
        "quit" => { ..model, stdio_reply: "BYE" }
        "note" => {
            rest = tail_after_first_space(cmd.raw)
            split = split_first_word(rest)
            if split.first == "" {
                { ..model, stdio_reply: "ERR: missing_note_name" }
            } else {
                updated = save_note(model, split.first, split.rest, "public")
                { ..updated, stdio_reply: "NOTE_SAVED name=${split.first}" }
            }
        }
        "get" => {
            name = tail_after_first_space(cmd.raw)
            match find_note(model.notes, name) {
                Ok(n) => { ..model, active_note: n.name, stdio_reply: "NOTE ${n.name} ${n.content}" }
                Err(_) => { ..model, stdio_reply: "ERR: not_found" }
            }
        }
        "backlinks" => {
            target = tail_after_first_space(cmd.raw)
            bls = backlinks_for(model.notes, target)
            joined = Str.join_with(bls, ",")
            { ..model, stdio_reply: "BACKLINKS ${target} count=${U64.to_str(List.len(bls))} sources=${joined}" }
        }
        "graph" => {
            sub = tail_after_first_space(cmd.raw)
            if sub == "export" {
                exported = graph_records_of(model.notes)
                { ..model, stdio_reply: if exported == "" { "GRAPH_EXPORT empty" } else { exported } }
            } else if sub == "" {
                edges = count_edges(model.notes)
                { ..model, stdio_reply: "GRAPH notes=${U64.to_str(List.len(model.notes))} edges=${U64.to_str(edges)}" }
            } else {
                { ..model, stdio_reply: "ERR: usage: graph [export]" }
            }
        }
        "list" => {
            names = Str.join_with(List.map(model.notes, |n| n.name), ",")
            { ..model, stdio_reply: "NOTES count=${U64.to_str(List.len(model.notes))} items=${names}" }
        }
        "help" => {
            ..model,
            stdio_reply: "COMMANDS: note <name> <body> | get <name> | backlinks <target> | graph [export] | list | quit",
        }
        _ => { ..model, stdio_reply: "ERR: unknown_command" }
    }
}

stdio_view : Model -> Str
stdio_view = |model|
    if Str.starts_with(model.stdio_reply, "id.obsidian/v1:") {
        model.stdio_reply
    } else {
        Line.format_line(model.stdio_reply)
    }

# --- Domain operations -----------------------------------------------------

save_note : Model, Str, Str, Str -> Model
save_note = |model, name, content, policy| {
    parsed = parse_markdown(content)
    entry = {
        name: name,
        content: parsed.raw,
        frontmatter: parsed.frontmatter,
        links: parsed.links,
        policy: policy,
    }
    next_notes = if has_note(model.notes, name) {
        List.map(model.notes, |n| if n.name == name { entry } else { n })
    } else {
        List.append(model.notes, entry)
    }
    { ..model, notes: next_notes, active_note: name }
}

has_note : List(Note), Str -> Bool
has_note = |notes, name| List.any(notes, |n| n.name == name)

## First unused generated name at or after `note-${start}`. Generated
## names must never collide with an existing note: `save_note` updates
## by name, so a collision would silently overwrite that note (#22430).
## Note count is not a uniqueness guarantee (explicit names are free).
free_note_name : List(Note), U64 -> Str
free_note_name = |notes, start| {
    candidate = "note-${U64.to_str(start)}"
    if has_note(notes, candidate) {
        free_note_name(notes, start + 1)
    } else {
        candidate
    }
}

find_note : List(Note), Str -> Try(Note, [NotFound])
find_note = |notes, name| match List.find_first(notes, |n| n.name == name) {
    Ok(n) => Ok(n)
    Err(_) => Err(NotFound)
}

backlinks_for : List(Note), Str -> List(Str)
backlinks_for = |notes, target| {
    List.fold(notes, [], |acc, n| {
        if List.any(n.links, |l| l == target) {
            List.append(acc, n.name)
        } else {
            acc
        }
    })
}

count_edges : List(Note) -> U64
count_edges = |notes| List.fold(notes, 0, |acc, n| acc + List.len(n.links))

# --- Markdown frontmatter & [[wikilinks]] parser (single Str.to_utf8 pass) --

parse_markdown : Str -> { raw : Str, frontmatter : Str, links : List(Str) }
parse_markdown = |content| {
    bytes = Str.to_utf8(content)
    len = List.len(bytes)
    fm = extract_frontmatter_bytes(bytes, len)
    links = extract_wikilinks_bytes(bytes, 0, len, [])
    {
        raw: bytes_to_str(bytes),
        frontmatter: fm,
        links: links,
    }
}

## Extract leading YAML frontmatter bounded by `---\n` at byte 0 and `\n---`
## followed by `\n` or EOF. Unclosed or mid-doc `---` returns "".
extract_frontmatter_bytes : List(U8), U64 -> Str
extract_frontmatter_bytes = |bytes, len| {
    if len >= 4 and byte_at(bytes, 0) == 45 and byte_at(bytes, 1) == 45 and byte_at(bytes, 2) == 45 and byte_at(bytes, 3) == 10 {
        match find_closing_fence(bytes, 4, len) {
            Ok(end_idx) => bytes_to_str(List.sublist(bytes, { start: 4, len: end_idx - 4 }))
            Err(_) => ""
        }
    } else {
        ""
    }
}

find_closing_fence : List(U8), U64, U64 -> Try(U64, [NotFound])
find_closing_fence = |bytes, idx, len| {
    if idx + 3 > len {
        Err(NotFound)
    } else if byte_at(bytes, idx) == 45 and byte_at(bytes, idx + 1) == 45 and byte_at(bytes, idx + 2) == 45 {
        at_line_start = idx == 4 or byte_at(bytes, idx - 1) == 10
        after_ok = idx + 3 == len or byte_at(bytes, idx + 3) == 10 or byte_at(bytes, idx + 3) == 13
        if at_line_start and after_ok {
            Ok(idx)
        } else {
            find_closing_fence(bytes, idx + 1, len)
        }
    } else {
        find_closing_fence(bytes, idx + 1, len)
    }
}

## Extract distinct `[[target]]` and `[[target|label]]` targets from UTF-8.
extract_wikilinks_bytes : List(U8), U64, U64, List(Str) -> List(Str)
extract_wikilinks_bytes = |bytes, idx, len, acc| {
    if idx + 3 >= len {
        acc
    } else if single_backtick_at(bytes, idx) and !backtick_escaped(bytes, idx, Bool.False) {
        match find_single_backtick(bytes, idx + 1, len) {
            Ok(close) => extract_wikilinks_bytes(bytes, close + 1, len, acc)
            Err(_) => extract_wikilinks_bytes(bytes, idx + 1, len, acc)
        }
    } else if byte_at(bytes, idx) == 91 and byte_at(bytes, idx + 1) == 91 {
        match find_close_brackets(bytes, idx + 2, len, len) {
            Ok(link) => {
                target_bytes = List.sublist(bytes, { start: idx + 2, len: link.target_end - (idx + 2) })
                target = bytes_to_str(target_bytes)
                next_acc = if target != "" and !List.any(acc, |x| x == target) {
                    List.append(acc, target)
                } else {
                    acc
                }
                extract_wikilinks_bytes(bytes, link.close + 2, len, next_acc)
            }
            Err(_) => acc
        }
    } else {
        extract_wikilinks_bytes(bytes, idx + 1, len, acc)
    }
}

# Only the common single-backtick, same-line code span is in this parser.
# An unmatched opener does not suppress a real link later on the line.
single_backtick_at : List(U8), U64 -> Bool
single_backtick_at = |bytes, idx|
    byte_at(bytes, idx) == 96
    and (idx == 0 or byte_at(bytes, idx - 1) != 96)
    and byte_at(bytes, idx + 1) != 96

backtick_escaped : List(U8), U64, Bool -> Bool
backtick_escaped = |bytes, idx, escaped|
    if idx > 0 and byte_at(bytes, idx - 1) == 92 {
        backtick_escaped(bytes, idx - 1, !escaped)
    } else {
        escaped
    }

find_single_backtick : List(U8), U64, U64 -> Try(U64, [NotFound])
find_single_backtick = |bytes, idx, len| {
    b = byte_at(bytes, idx)
    if idx >= len or b == 10 or b == 13 {
        Err(NotFound)
    } else if single_backtick_at(bytes, idx) {
        Ok(idx)
    } else {
        find_single_backtick(bytes, idx + 1, len)
    }
}

find_close_brackets : List(U8), U64, U64, U64 -> Try({ close : U64, target_end : U64 }, [NotFound])
find_close_brackets = |bytes, idx, len, alias| {
    if idx + 1 >= len {
        Err(NotFound)
    } else {
        b = byte_at(bytes, idx)
        if b == 10 or b == 13 or b == 91 {
            Err(NotFound)
        } else if b == 93 and byte_at(bytes, idx + 1) == 93 {
            Ok({ close: idx, target_end: if alias == len { idx } else { alias } })
        } else {
            first_alias = if b == 124 and alias == len { idx } else { alias }
            find_close_brackets(bytes, idx + 1, len, first_alias)
        }
    }
}

# --- Composable id-layout & Semantic UI view -------------------------------

vault_layout_tree = Layout.preset_multi_side_panel

view : Model -> Str
view = |model| layout(model, 1200, 800)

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
    slots = Layout.collect_slots(vault_layout_tree)
    slot_count = List.len(slots)

    file_items = if List.is_empty(model.notes) {
        [Ui.item_text("(empty vault)")]
    } else {
        List.map(model.notes, |n| {
            marker = if n.name == model.active_note { "* " } else { "  " }
            Ui.item_text("${marker}${n.name} (${U64.to_str(List.len(n.links))} links)")
        })
    }
    sidebar_node = Ui.sidebar("Vault", [
        Ui.heading(2, "Notes (${U64.to_str(List.len(model.notes))})"),
        Ui.list("unordered", file_items),
    ])

    active_body = match find_note(model.notes, model.active_note) {
        Ok(n) => n.content
        Err(_) => "Select or create a note to begin."
    }
    active_fm = match find_note(model.notes, model.active_note) {
        Ok(n) => if n.frontmatter == "" { "none" } else { "yaml-present" }
        Err(_) => "none"
    }
    editor_panel = Ui.panel("Editor: ${model.active_note}", [
        Ui.note("frontmatter=${active_fm}"),
        Ui.text(active_body),
        Ui.form("save_note", [
            Ui.field("text", "Note Name", "name", model.active_note),
            Ui.field("text", "Markdown", "content", active_body),
            Ui.button("save", "Save"),
        ]),
    ])

    bls = if model.active_note == "" { [] } else { backlinks_for(model.notes, model.active_note) }
    bl_items = if List.is_empty(bls) {
        [Ui.item_text("(no backlinks)")]
    } else {
        List.map(bls, |src| Ui.item_text("[[${src}]] -> [[${model.active_note}]]"))
    }
    graph_panel = Ui.panel("Backlinks & Graph", [
        Ui.text("Edges: ${U64.to_str(count_edges(model.notes))}"),
        Ui.list("unordered", bl_items),
    ])

    body = match bp {
        SM => Ui.section("Vault", [editor_panel, graph_panel])
        MD => Ui.split("h", [30, 70], [sidebar_node, editor_panel])
        _ => Ui.split("h", [22, 52, 26], [sidebar_node, editor_panel, graph_panel])
    }

    status = Ui.status_bar_text(
        "Vault",
        "notes=${U64.to_str(List.len(model.notes))} edges=${U64.to_str(count_edges(model.notes))} panes=${U64.to_str(slot_count)} bp=${bp_str}",
    )
    doc = Ui.doc(
        "Vault",
        Ui.document([Ui.page("Vault", [body, status])]),
        [Ui.action("save", "save_note", "Save Note"), Ui.action("graph", "toggle_graph", "Graph")],
    )
    Ui.render_json(doc)
}

# --- Records, Wants, Snapshot / Restore (100% wasm32-safe JSON) ------------

wants : Model -> Str
wants = |_model| "{\"v\":1,\"subscribe\":[\"notes\"],\"requests\":[]}"

records : Model -> Str
records = |model| {
    notes_json = Str.join_with(List.map(model.notes, encode_note_record), ",")
    edges_json = Str.join_with(collect_edge_json(model.notes), ",")
    graph_j = Line.json_quote(graph_records_of(model.notes))
    "{\"app_id\":\"obsidian\",\"events\":${U64.to_str(model.events)},\"last_participant\":${U64.to_str(model.last_participant)},\"last_payload\":${Line.json_quote(model.last_payload)},\"active_note\":${Line.json_quote(model.active_note)},\"notes\":[${notes_json}],\"backlink_edges\":[${edges_json}],\"graph_records\":${graph_j}}"
}

## Emit newline-delimited ID-graph triples (subject<TAB>predicate<TAB>json_object)
## under id.obsidian/v1 for every note and outgoing wikilink edge.
graph_records_of : List(Note) -> Str
graph_records_of = |notes| {
    lines = List.fold(notes, [], |acc, n| {
        subject = "id.obsidian/v1:note:${encode_id_component(n.name)}"
        has_fm = if n.frontmatter == "" { "false" } else { "true" }
        base = [
            triple_line(subject, "type", Line.json_quote("note")),
            triple_line(subject, "name", Line.json_quote(n.name)),
            triple_line(subject, "policy", Line.json_quote(n.policy)),
            triple_line(subject, "has_frontmatter", has_fm),
            triple_line(subject, "link_count", U64.to_str(List.len(n.links))),
        ]
        edge_lines = List.map(n.links, |tgt| triple_line(subject, "links_to", Line.json_quote(tgt)))
        List.concat(acc, List.concat(base, edge_lines))
    })
    Str.join_with(lines, "\n")
}

triple_line : Str, Str, Str -> Str
triple_line = |subject, predicate, obj| "${subject}\t${predicate}\t${obj}"

encode_id_component : Str -> Str
encode_id_component = |text| {
    encoded = List.fold(Str.to_utf8(text), [], |out, b| {
        is_unreserved =
            (b >= 65 and b <= 90) or
            (b >= 97 and b <= 122) or
            (b >= 48 and b <= 57) or
            b == 45 or b == 95 or b == 46
        if is_unreserved {
            List.append(out, b)
        } else {
            List.concat(out, [37, hex_upper(b / 16), hex_upper(b % 16)])
        }
    })
    bytes_to_str(encoded)
}

hex_upper : U8 -> U8
hex_upper = |n| if n < 10 { 48 + n } else { 55 + n }

encode_note_record : Note -> Str
encode_note_record = |n| {
    links_j = Str.join_with(List.map(n.links, Line.json_quote), ",")
    has_fm = if n.frontmatter == "" { "false" } else { "true" }
    "{\"name\":${Line.json_quote(n.name)},\"has_frontmatter\":${has_fm},\"policy\":${Line.json_quote(n.policy)},\"links\":[${links_j}]}"
}

collect_edge_json : List(Note) -> List(Str)
collect_edge_json = |notes| {
    List.fold(notes, [], |acc, n| {
        List.fold(n.links, acc, |inner, tgt| {
            List.append(inner, "{\"from\":${Line.json_quote(n.name)},\"to\":${Line.json_quote(tgt)}}")
        })
    })
}

snapshot : Model -> Str
snapshot = |model| {
    notes_j = Str.join_with(List.map(model.notes, encode_note_snap), ",")
    "{\"v\":\"OBS1\",\"events\":${U64.to_str(model.events)},\"lp\":${U64.to_str(model.last_participant)},\"pl\":${Line.json_quote(model.last_payload)},\"active\":${Line.json_quote(model.active_note)},\"notes\":[${notes_j}]}"
}

encode_note_snap : Note -> Str
encode_note_snap = |n| {
    "{\"name\":${Line.json_quote(n.name)},\"content\":${Line.json_quote(n.content)},\"policy\":${Line.json_quote(n.policy)}}"
}

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) =>
        if str_field(doc, "v") != "OBS1" {
            init(0)
        } else {
            restored_notes = List.map(arr_field(doc, "notes"), |item| {
                name = str_field(item, "name")
                content = str_field(item, "content")
                pol = str_field(item, "policy")
                parsed = parse_markdown(content)
                {
                    name: name,
                    content: parsed.raw,
                    frontmatter: parsed.frontmatter,
                    links: parsed.links,
                    policy: if pol == "private" { "private" } else { "public" },
                }
            })
            {
                notes: restored_notes,
                active_note: str_field(doc, "active"),
                events: u64_field(doc, "events"),
                last_participant: u64_field(doc, "lp"),
                last_payload: str_field(doc, "pl"),
                stdio_reply: "READY Vault",
            }
        }
}

# --- Shared wasm32-safe helpers --------------------------------------------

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
    if n == 0 {
        fallback
    } else if n > 65535 {
        65535.U32
    } else {
        n.to_u32_wrap()
    }

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| List.get(bytes, idx) ?? 0

bytes_to_str : List(U8) -> Str
bytes_to_str = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

# --- Unit expect tests -----------------------------------------------------

expect {
    m0 = init(1)
    md = "---\ntitle: Café / 東京 🚀\ntags: [αβγ, 棋盤]\n\nauthor: alice\n---\n\nSee [[TargetNote]] and [[Café / 東京]]\n"
    m1 = update(m0, 1, md)
    restored = restore(snapshot(m1))
    restored.last_payload == md and List.len(restored.notes) == 1 and backlinks_for(restored.notes, "TargetNote") == ["note-1"]
}

expect {
    m0 = stdio_init(0)
    m1 = stdio_update(m0, "note daily-1 Hello [[TargetNote]]")
    m2 = stdio_update(m1, "get daily-1")
    stdio_view(m1) == "NOTE_SAVED name=daily-1" and stdio_view(m2) == "NOTE daily-1 Hello [[TargetNote]]"
}

expect {
    m0 = init(0)
    v_wide = layout(m0, 1440, 900)
    v_narrow = layout(m0, 60, 20)
    Str.contains(v_wide, "\"kind\":\"semantic\"") and Str.contains(v_narrow, "\"kind\":\"semantic\"") and !Line.has_escape(v_wide)
}

expect {
    bad = restore("<<<malformed>>>")
    bad.events == 0 and List.is_empty(bad.notes)
}

expect {
    target = stdio_update(stdio_init(0), "note Café definition")
    text = "See [[Café|東京 🚀]] and [[Café]] or [[Café|again]], not [[|empty]]."
    saved = stdio_update(target, "note source ${text}")
    restored = restore(snapshot(saved))
    indexed = match find_note(restored.notes, "source") {
        Ok(note) => note.content == text and note.links == ["Café"]
        Err(_) => Bool.False
    }
    indexed
    and backlinks_for(restored.notes, "Café") == ["source"]
    and List.is_empty(backlinks_for(restored.notes, "Café|東京 🚀"))
    and stdio_view(stdio_update(restored, "backlinks Café")) == "BACKLINKS Café count=1 sources=source"
}

expect {
    text = "Use `[[Example]]` then [[Real|here]]; an unmatched ` before [[Another]]."
    note = stdio_update(stdio_init(0), "note sample ${text}")
    restored = restore(snapshot(note))
    indexed = match find_note(restored.notes, "sample") {
        Ok(saved) => saved.content == text and saved.links == ["Real", "Another"]
        Err(_) => Bool.False
    }
    indexed
    and List.is_empty(backlinks_for(note.notes, "Example"))
    and List.is_empty(backlinks_for(restored.notes, "Example"))
    and stdio_view(stdio_update(restored, "backlinks Real")) == "BACKLINKS Real count=1 sources=sample"
    and backlinks_for(restored.notes, "Another") == ["sample"]
}

expect {
    # #22430 regression: an unnamed save must not overwrite note-2.
    first = update(init(0), 1, "{\"kind\":\"SaveNote\",\"name\":\"note-2\",\"content\":\"---\\ntitle: Keep\\n---\\n\\nKeep this [[Target]]\",\"policy\":\"private\"}")
    second = update(first, 1, "{\"kind\":\"SaveNote\",\"content\":\"New note\"}")
    kept = match find_note(second.notes, "note-2") {
        Ok(n) => n.content == "---\ntitle: Keep\n---\n\nKeep this [[Target]]" and n.frontmatter == "title: Keep\n" and n.links == ["Target"] and n.policy == "private"
        Err(_) => Bool.False
    }
    kept
    and List.len(second.notes) == 2
    and second.active_note == "note-3"
    and match find_note(second.notes, "note-3") {
        Ok(n) => n.content == "New note" and n.policy == "public"
        Err(_) => Bool.False
    }
}

expect {
    # Empty name + `save` spelling also allocate; several occupied
    # candidates are skipped, including after snapshot/restore; an
    # explicit-name save still updates in place (#22430).
    m1 = update(init(0), 1, "{\"kind\":\"save\",\"name\":\"note-1\",\"content\":\"one\"}")
    m2 = update(m1, 1, "{\"kind\":\"SaveNote\",\"name\":\"note-2\",\"content\":\"two\"}")
    m3 = update(m2, 1, "{\"kind\":\"SaveNote\",\"name\":\"note-3\",\"content\":\"three\"}")
    restored = restore(snapshot(m3))
    m4 = update(restored, 1, "{\"kind\":\"save\",\"name\":\"\",\"content\":\"four\"}")
    m5 = update(m4, 1, "{\"kind\":\"SaveNote\",\"content\":\"five\"}")
    m6 = update(m5, 1, "{\"kind\":\"SaveNote\",\"name\":\"note-2\",\"content\":\"two-updated\"}")
    List.len(m4.notes) == 4
    and m4.active_note == "note-4"
    and List.len(m5.notes) == 5
    and m5.active_note == "note-5"
    and List.len(m6.notes) == 5
    and match find_note(m6.notes, "note-2") {
        Ok(n) => n.content == "two-updated"
        Err(_) => Bool.False
    }
    and match find_note(m6.notes, "note-1") {
        Ok(n) => n.content == "one"
        Err(_) => Bool.False
    }
}

expect {
    # ID Graph emission: graph summary stays intact, graph export emits
    # id.obsidian/v1 tab-delimited triples, and records() exposes graph_records.
    empty = stdio_init(0)
    empty_export = stdio_update(empty, "graph export")
    m1 = stdio_update(empty, "note note-a See [[Target Note]]")
    m2 = stdio_update(m1, "note quote \"hi\" See [[note-a]]")
    m_sum = stdio_update(m2, "graph")
    m_exp = stdio_update(m2, "graph export")
    exported = stdio_view(m_exp)
    rec = records(m2)
    stdio_view(empty_export) == "GRAPH_EXPORT empty"
    and stdio_view(m_sum) == "GRAPH notes=2 edges=2"
    and Str.contains(exported, "id.obsidian/v1:note:note-a\ttype\t\"note\"")
    and Str.contains(exported, "id.obsidian/v1:note:note-a\tlinks_to\t\"Target Note\"")
    and Str.contains(exported, "id.obsidian/v1:note:quote\tname\t\"quote\"")
    and Str.contains(exported, "id.obsidian/v1:note:quote\tlinks_to\t\"note-a\"")
    and !Line.has_escape(exported)
    and Str.contains(rec, "\"graph_records\":\"id.obsidian/v1:note:note-a\\ttype\\t\\\"note\\\"")
    and Str.contains(rec, "\"backlink_edges\":[")
}

expect {
    # Subject percent-encoding prevents whitespace/punctuation collisions in triples.
    m1 = update(init(0), 1, "{\"kind\":\"SaveNote\",\"name\":\"a b\\t\\\"c\",\"content\":\"---\\ntitle: T\\n---\\n\\nLink [[dest\\\"1]]\"}")
    g = graph_records_of(m1.notes)
    Str.contains(g, "id.obsidian/v1:note:a%20b%09%22c\ttype\t\"note\"")
    and Str.contains(g, "id.obsidian/v1:note:a%20b%09%22c\thas_frontmatter\ttrue")
    and Str.contains(g, "id.obsidian/v1:note:a%20b%09%22c\tlinks_to\t\"dest\\\"1\"")
    and !Line.has_escape(g)
}

