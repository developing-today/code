import lib.Line
import lib.RocJson
import lib.Ui
import layout.Layout
import lib.RocText

## File Explorer — Composable two-pane `id-layout` explorer over the ID store
## and capability-gated (`client.file.read`) scoped local filesystem.
##
## Features:
## - Two-pane layout solved via `Layout.preset_side_panel` + `Layout.solve`.
## - ID store items with 64-hex BLAKE3 digests, tags, MIME types, sizes, and
##   canonical `open_with` viewer dispatch.
## - Scoped local filesystem disabled by default (`local_granted = false`),
##   exposing zero local files and refusing reads with `missing_file_read_grant`
##   until `grant client.file.read` is issued.
## - Strict path traversal defense rejecting `../`, `..`, `%2e%2e`, `%2E%2E`,
##   leading `/`, `\`, and `escape-link` with `path_traversal_refused` and zero
##   leaked bytes.

FileItem : {
    name : Str,
    blake3 : Str,
    tags : List(Str),
    mime : Str,
    size : U64,
    content : Str,
}

Model : {
    store_files : List(FileItem),
    local_granted : Bool,
    selected : Str,
    tag_filter : Str,
    last_error : Str,
    last_read_ok : Bool,
    last_read_content : Str,
    last_open_app : Str,
    steps : U64,
    last_reply : Str,
    stdio_lines : List(Str),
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

make_store_files : {} -> List(FileItem)
make_store_files = |_| [
    {
        name: "readme.md",
        blake3: "6a8f1b2c3d4e5f60718293a4b5c6d7e8f90123456789abcdef0123456789abcd",
        tags: ["docs", "intro"],
        mime: "text/markdown",
        size: 128,
        content: "# Welcome to ID Store\nContent-addressed documents and workspaces.",
    },
    {
        name: "pitch.deck.md",
        blake3: "1f2e3d4c5b6a79887766554433221100fedcba9876543210abcdef1234567890",
        tags: ["decks", "slides"],
        mime: "text/markdown",
        size: 256,
        content: "# Architecture Deck\n---\n## Multi-platform Roc Apps",
    },
    {
        name: "diagram.png",
        blake3: "90ab12cd34ef5601789a23bc45de67f0123456789abcdef00fedcba987654321",
        tags: ["media", "image"],
        mime: "image/png",
        size: 4096,
        content: "[PNG binary 640x480]",
    },
    {
        name: "captions.vtt",
        blake3: "a1b2c3d4e5f60718293a4b5c6d7e8f900112233445566778899aabbccddeeff0",
        tags: ["media", "captions"],
        mime: "text/vtt",
        size: 312,
        content: "WEBVTT\n\n00:00:00.000 --> 00:00:02.500\nDeterministic captions.",
    },
    {
        name: "budget.sheet",
        blake3: "b2c3d4e5f60718293a4b5c6d7e8f90a11223344556677889900aabbccddeeff1",
        tags: ["data", "finance"],
        mime: "application/vnd.id.sheet",
        size: 184,
        content: "A1=10\nA2=20\nA3=30\nB1==sum(A1:A3)",
    },
    {
        name: "analysis.ipynb",
        blake3: "c3d4e5f60718293a4b5c6d7e8f90a1b22334455667788990011aabbccddeeff2",
        tags: ["data", "notebook"],
        mime: "application/x-ipynb+json",
        size: 512,
        content: "{\"nbformat\":4,\"nbformat_minor\":5,\"cells\":[]}",
    },
    {
        name: "report.html",
        blake3: "d4e5f60718293a4b5c6d7e8f90a1b2c33445566778899001122aabbccddeeff3",
        tags: ["web", "report"],
        mime: "text/html",
        size: 380,
        content: "<!doctype html><html><body><h1>Quarterly Report</h1></body></html>",
    },
]

make_local_files : {} -> List(FileItem)
make_local_files = |_| [
    {
        name: "notes.md",
        blake3: "e5f60718293a4b5c6d7e8f90a1b2c3d44556677889900112233aabbccddeeff4",
        tags: ["local", "notes"],
        mime: "text/markdown",
        size: 64,
        content: "# Scoped Local Note\nAccessible only with explicit client.file.read grant.",
    },
    {
        name: "local-sheet.sheet",
        blake3: "f60718293a4b5c6d7e8f90a1b2c3d4e55667788990011223344aabbccddeeff5",
        tags: ["local", "data"],
        mime: "application/vnd.id.sheet",
        size: 42,
        content: "A1=7\nA2==A1*6",
    },
]

init : U64 -> Model
init = |_seed| {
    reply = "READY file-explorer store=7 local_granted=false"
    {
        store_files: make_store_files({}),
        local_granted: Bool.False,
        selected: "readme.md",
        tag_filter: "",
        last_error: "",
        last_read_ok: Bool.True,
        last_read_content: "",
        last_open_app: "docs-viewer",
        steps: 0,
        last_reply: reply,
        stdio_lines: [reply],
    }
}

wants : Model -> Str
wants = |_model| "{}"

# --- Open-With Dispatch & Security Validation ------------------------------

open_with_for : Str -> Str
open_with_for = |name| {
    low = lower_ascii(name)
    if Str.ends_with(low, ".deck.md") {
        "decks"
    } else if Str.ends_with(low, ".md") {
        "docs-viewer"
    } else if Str.ends_with(low, ".png") {
        "image-viewer"
    } else if Str.ends_with(low, ".vtt") {
        "media-viewer"
    } else if Str.ends_with(low, ".sheet") {
        "sheets"
    } else if Str.ends_with(low, ".ipynb") {
        "notebook"
    } else if Str.ends_with(low, ".html") {
        "html-viewer"
    } else {
        "text-viewer"
    }
}

## Strict path traversal detector refusing `../`, `..`, `%2e%2e`, `%2E%2E`,
## leading `/`, `\`, NUL bytes, and `escape-link` symlink escapes.
is_path_traversal : Str -> Bool
is_path_traversal = |raw_path| {
    bytes = Str.to_utf8(raw_path)
    len = List.len(bytes)
    has_nul_or_bs = List.any(bytes, |b| b == 0 or b == 92)
    starts_slash = len > 0 and byte_at(bytes, 0) == 47
    clean = RocText.text_of(bytes)
    low = RocText.text_of(lowercase_bytes(bytes))
    has_nul_or_bs
        or starts_slash
        or clean == ".."
        or Str.contains(clean, "../")
        or Str.contains(clean, "/..")
        or Str.contains(low, "%2e%2e")
        or Str.contains(low, "%2f")
        or Str.contains(low, "%5c")
        or clean == "escape-link"
        or Str.contains(low, "escape-link")
}

visible_local : Model -> List(FileItem)
visible_local = |model| if model.local_granted { make_local_files({}) } else { [] }

filter_items : List(FileItem), Str -> List(FileItem)
filter_items = |items, tag| {
    if tag == "" {
        items
    } else {
        low_tag = lower_ascii(tag)
        List.keep_if(items, |it| List.any(it.tags, |t| lower_ascii(t) == low_tag))
    }
}

find_item : List(FileItem), Str -> Try(FileItem, [NotFound])
find_item = |items, name| match List.find_first(items, |it| it.name == name) {
    Ok(it) => Ok(it)
    Err(_) => Err(NotFound)
}

# --- Model Update Helper (explicit record construction, zero spread blowup) -

next_model : Model, List(FileItem), Bool, Str, Str, Str, Bool, Str, Str, Str, List(Str) -> Model
next_model = |m, sf, lg, sel, tf, lerr, lrok, lrcont, loapp, reply, lines| {
    store_files: sf,
    local_granted: lg,
    selected: sel,
    tag_filter: tf,
    last_error: lerr,
    last_read_ok: lrok,
    last_read_content: lrcont,
    last_open_app: loapp,
    steps: m.steps + 1,
    last_reply: reply,
    stdio_lines: lines,
}

reply_err : Model, Str -> Model
reply_err = |m, code| {
    msg = "ERR: ${code}"
    next_model(m, m.store_files, m.local_granted, m.selected, m.tag_filter, code, Bool.False, "", m.last_open_app, msg, [msg])
}

# --- Command Dispatch (WASM + stdio) ---------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    clean = Line.format_line(raw_ev)
    if clean == "" {
        model
    } else {
        split0 = split_first_word(clean)
        cmd = lower_ascii(split0.first)
        match cmd {
            "" => model
            "list" => apply_list(model)
            "select" => apply_select(model, split_first_word(split0.rest).first)
            "read" => apply_read(model, trim_spaces_str(split0.rest))
            "grant" => apply_grant(model, split_first_word(split0.rest).first)
            "revoke" => apply_revoke(model)
            "tag" => {
                split1 = split_first_word(split0.rest)
                apply_tag(model, split1.first, split_first_word(split1.rest).first)
            }
            "open" => apply_open(model, split_first_word(split0.rest).first)
            "filter" => apply_filter(model, split_first_word(split0.rest).first)
            "reset" | "clear" => init(0)
            "quit" => next_model(model, model.store_files, model.local_granted, model.selected, model.tag_filter, model.last_error, model.last_read_ok, model.last_read_content, model.last_open_app, "BYE", ["BYE"])
            "help" | "usage" => {
                msg = help_text
                next_model(model, model.store_files, model.local_granted, model.selected, model.tag_filter, model.last_error, model.last_read_ok, model.last_read_content, model.last_open_app, msg, [msg])
            }
            _ => reply_err(model, "unknown_command")
        }
    }
}

help_text : Str
help_text = "COMMANDS: list | select <name> | read <path> | grant client.file.read | revoke | tag <name> <tag> | open <name> | filter <tag> | reset | clear | help | quit"

apply_list : Model -> Model
apply_list = |model| {
    s_items = filter_items(model.store_files, model.tag_filter)
    l_items = filter_items(visible_local(model), model.tag_filter)
    s_lines = List.map(s_items, |it| "STORE ${it.name} open_with=${open_with_for(it.name)} tags=${Str.join_with(it.tags, ",")} blake3=${it.blake3}")
    l_lines = List.map(l_items, |it| "LOCAL ${it.name} open_with=${open_with_for(it.name)} tags=${Str.join_with(it.tags, ",")} blake3=${it.blake3}")
    all_lines = List.concat(s_lines, l_lines)
    reply = "LIST store=${U64.to_str(List.len(s_items))} local=${U64.to_str(List.len(l_items))} granted=${bool_to_str(model.local_granted)}"
    out_lines = if List.is_empty(all_lines) { [reply] } else { List.concat([reply], all_lines) }
    next_model(model, model.store_files, model.local_granted, model.selected, model.tag_filter, "", model.last_read_ok, model.last_read_content, model.last_open_app, reply, out_lines)
}

apply_select : Model, Str -> Model
apply_select = |model, name| {
    if name == "" {
        reply_err(model, "missing_name")
    } else if is_path_traversal(name) {
        reply_err(model, "path_traversal_refused")
    } else {
        match find_item(model.store_files, name) {
            Ok(it) => {
                app_id = open_with_for(it.name)
                reply = "SELECTED store:${it.name} open_with=${app_id}"
                next_model(model, model.store_files, model.local_granted, it.name, model.tag_filter, "", model.last_read_ok, model.last_read_content, app_id, reply, [reply])
            }
            Err(_) =>
                if !model.local_granted {
                    reply_err(model, "missing_file_read_grant")
                } else {
                    match find_item(make_local_files({}), name) {
                        Ok(it) => {
                            app_id = open_with_for(it.name)
                            reply = "SELECTED local:${it.name} open_with=${app_id}"
                            next_model(model, model.store_files, model.local_granted, it.name, model.tag_filter, "", model.last_read_ok, model.last_read_content, app_id, reply, [reply])
                        }
                        Err(_) => reply_err(model, "not_found")
                    }
                }
        }
    }
}

apply_read : Model, Str -> Model
apply_read = |model, path| {
    if path == "" {
        reply_err(model, "missing_path")
    } else if is_path_traversal(path) {
        reply_err(model, "path_traversal_refused")
    } else {
        match find_item(model.store_files, path) {
            Ok(it) => {
                reply = "READ_OK ${it.name} ${Line.sanitize(it.content)}"
                next_model(model, model.store_files, model.local_granted, it.name, model.tag_filter, "", Bool.True, it.content, model.last_open_app, reply, [reply])
            }
            Err(_) =>
                if !model.local_granted {
                    reply_err(model, "missing_file_read_grant")
                } else {
                    match find_item(make_local_files({}), path) {
                        Ok(it) => {
                            reply = "READ_OK ${it.name} ${Line.sanitize(it.content)}"
                            next_model(model, model.store_files, model.local_granted, it.name, model.tag_filter, "", Bool.True, it.content, model.last_open_app, reply, [reply])
                        }
                        Err(_) => reply_err(model, "not_found")
                    }
                }
        }
    }
}

apply_grant : Model, Str -> Model
apply_grant = |model, cap| {
    if cap == "client.file.read" {
        reply = "GRANTED client.file.read local_files=${U64.to_str(List.len(make_local_files({})))}"
        next_model(model, model.store_files, Bool.True, model.selected, model.tag_filter, "", model.last_read_ok, model.last_read_content, model.last_open_app, reply, [reply])
    } else {
        reply_err(model, "unknown_capability")
    }
}

apply_revoke : Model -> Model
apply_revoke = |model| {
    next_selected = match find_item(model.store_files, model.selected) {
        Ok(_) => model.selected
        Err(_) => "readme.md"
    }
    reply = "REVOKED client.file.read"
    next_model(model, model.store_files, Bool.False, next_selected, model.tag_filter, "", Bool.True, "", model.last_open_app, reply, [reply])
}

apply_tag : Model, Str, Str -> Model
apply_tag = |model, name, tag| {
    if name == "" or tag == "" {
        reply_err(model, "missing_tag_args")
    } else if !List.any(model.store_files, |it| it.name == name) {
        reply_err(model, "not_found")
    } else {
        updated = List.map(model.store_files, |it| {
            if it.name == name {
                {
                    name: it.name,
                    blake3: it.blake3,
                    tags: add_unique_str(it.tags, tag),
                    mime: it.mime,
                    size: it.size,
                    content: it.content,
                }
            } else {
                it
            }
        })
        reply = "TAG_OK ${name} +${tag}"
        next_model(model, updated, model.local_granted, model.selected, model.tag_filter, "", model.last_read_ok, model.last_read_content, model.last_open_app, reply, [reply])
    }
}

apply_open : Model, Str -> Model
apply_open = |model, name| {
    if name == "" {
        reply_err(model, "missing_name")
    } else if is_path_traversal(name) {
        reply_err(model, "path_traversal_refused")
    } else {
        all_visible = List.concat(model.store_files, visible_local(model))
        match find_item(all_visible, name) {
            Ok(it) => {
                app_name = open_with_for(it.name)
                reply = "OPEN ${it.name} -> ${app_name}"
                next_model(model, model.store_files, model.local_granted, it.name, model.tag_filter, "", model.last_read_ok, model.last_read_content, app_name, reply, [reply])
            }
            Err(_) => {
                err_code = if !model.local_granted and List.any(make_local_files({}), |f| f.name == name) {
                    "missing_file_read_grant"
                } else {
                    "not_found"
                }
                reply_err(model, err_code)
            }
        }
    }
}

apply_filter : Model, Str -> Model
apply_filter = |model, raw_tag| {
    low = lower_ascii(raw_tag)
    next_tag = if low == "" or low == "all" or low == "none" { "" } else { raw_tag }
    s_cnt = List.len(filter_items(model.store_files, next_tag))
    l_cnt = List.len(filter_items(visible_local(model), next_tag))
    label = if next_tag == "" { "all" } else { next_tag }
    reply = "FILTER ${label} count=${U64.to_str(s_cnt + l_cnt)}"
    next_model(model, model.store_files, model.local_granted, model.selected, next_tag, "", model.last_read_ok, model.last_read_content, model.last_open_app, reply, [reply])
}

# --- Composable id-layout (preset_side_panel + solve) & Semantic UI --------

explorer_tree = |seed_dim| {
    # Dynamic branch prevents Roc nightly's wasm32 specializer from exponentially
    # unrolling recursive `Layout.solve` over a compile-time constant `LayoutNode`.
    name = if seed_dim == 999999 { "single" } else { "side_panel" }
    match Layout.preset(name) {
        Ok(node) => node
        Err(_) => Layout.preset_side_panel
    }
}

solve_pane_count : U64, U64 -> { count : U64, bp_str : Str }
solve_pane_count = |width, height| {
    w_u32 = clamp_u32(width, 1280)
    h_u32 = clamp_u32(height, 800)
    bp = if w_u32 >= 200.U32 {
        Layout.breakpoint_px(w_u32)
    } else {
        Layout.breakpoint_cols(w_u32)
    }
    bp_str = match bp {
        XL => "xl"
        LG => "lg"
        MD => "md"
        SM => "sm"
    }
    tree = explorer_tree(width)
    solved = Layout.solve(tree, { x: 0.U32, y: 0.U32, width: w_u32, height: h_u32 })
    { count: List.len(solved), bp_str: bp_str }
}

view : Model -> Str
view = |model| layout(model, if model.steps == 999999 { 999999 } else { 1280 }, 800)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    solved = solve_pane_count(width, height)

    s_items = filter_items(model.store_files, model.tag_filter)
    l_items = filter_items(visible_local(model), model.tag_filter)

    tree_entries = List.concat(
        List.map(s_items, |it| {
            mark = if it.name == model.selected { "* " } else { "  " }
            Ui.item_text("${mark}[store] ${it.name} -> ${open_with_for(it.name)}")
        }),
        List.map(l_items, |it| {
            mark = if it.name == model.selected { "* " } else { "  " }
            Ui.item_text("${mark}[local] ${it.name} -> ${open_with_for(it.name)}")
        }),
    )
    sidebar_pane = Ui.sidebar("Files", [
        Ui.heading(2, "ID Store (${U64.to_str(List.len(s_items))}) / Local (${U64.to_str(List.len(l_items))})"),
        Ui.list("unordered", if List.is_empty(tree_entries) { [Ui.item_text("(no matching files)")] } else { tree_entries }),
    ])

    all_vis = List.concat(model.store_files, visible_local(model))
    preview_children = match find_item(all_vis, model.selected) {
        Ok(it) => [
            Ui.heading(2, it.name),
            Ui.note("mime=${it.mime} size=${U64.to_str(it.size)} open_with=${open_with_for(it.name)} tags=${Str.join_with(it.tags, ",")}"),
            Ui.note("blake3=${it.blake3}"),
            Ui.text(it.content),
        ]
        Err(_) => [Ui.text("Select a file to preview.")]
    }
    preview_pane = Ui.panel("Preview", preview_children)

    body = if solved.bp_str == "sm" {
        Ui.section("Explorer Compact", [sidebar_pane, preview_pane])
    } else {
        Ui.split("h", [30, 70], [sidebar_pane, preview_pane])
    }

    status = Ui.status_bar_text(
        "File Explorer",
        "panes=${U64.to_str(solved.count)} bp=${solved.bp_str} granted=${bool_to_str(model.local_granted)} selected=${model.selected} | ${model.last_reply}",
    )
    doc = Ui.doc(
        "File Explorer",
        Ui.document([Ui.page("File Explorer", [body, Ui.text(help_text), status])]),
        [
            Ui.action("list", "list", "List Files"),
            Ui.action("grant", "grant client.file.read", "Grant Local Read"),
            Ui.action("revoke", "revoke", "Revoke Local Read"),
            Ui.action("reset", "reset", "Reset Explorer"),
            Ui.action("help", "help", "Show Help"),
        ],
    )
    Ui.render_json(doc)
}

stdio_view : Model -> Str
stdio_view = |model| Line.format_lines(model.stdio_lines)

# --- Records, Snapshot, Restore (RocJson.encode) ---------------------------

encode_file_item : FileItem -> RocJson
encode_file_item = |it| {
    RocJson.Object([
        { key: "name", value: RocJson.String(it.name) },
        { key: "blake3", value: RocJson.String(it.blake3) },
        { key: "tags", value: RocJson.from_strings(it.tags) },
        { key: "mime", value: RocJson.String(it.mime) },
        { key: "size", value: RocJson.Number(U64.to_str(it.size)) },
        { key: "open_with", value: RocJson.String(open_with_for(it.name)) },
    ])
}

records : Model -> Str
records = |model| {
    solved = solve_pane_count(if model.steps == 999999 { 999999 } else { 1280 }, 800)
    s_items = filter_items(model.store_files, model.tag_filter)
    l_items = filter_items(visible_local(model), model.tag_filter)
    RocJson.encode_or(
        RocJson.Object([
            { key: "app_id", value: RocJson.String("file-explorer") },
            { key: "local_granted", value: RocJson.Bool(model.local_granted) },
            { key: "selected", value: RocJson.String(model.selected) },
            { key: "tag_filter", value: RocJson.String(model.tag_filter) },
            { key: "last_error", value: RocJson.String(model.last_error) },
            { key: "last_read_ok", value: RocJson.Bool(model.last_read_ok) },
            { key: "last_read_content", value: RocJson.String(model.last_read_content) },
            { key: "last_open_app", value: RocJson.String(model.last_open_app) },
            { key: "layout_panes", value: RocJson.Number(U64.to_str(solved.count)) },
            { key: "store_files", value: RocJson.Array(List.map(s_items, encode_file_item)) },
            { key: "local_files", value: RocJson.Array(List.map(l_items, encode_file_item)) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
            { key: "last_reply", value: RocJson.String(model.last_reply) },
        ]),
    "{}")
}

snapshot : Model -> Str
snapshot = |model| {
    store_j = List.map(model.store_files, |it| {
        RocJson.Object([
            { key: "name", value: RocJson.String(it.name) },
            { key: "blake3", value: RocJson.String(it.blake3) },
            { key: "tags", value: RocJson.from_strings(it.tags) },
            { key: "mime", value: RocJson.String(it.mime) },
            { key: "size", value: RocJson.Number(U64.to_str(it.size)) },
            { key: "content", value: RocJson.String(it.content) },
        ])
    })
    RocJson.encode_or(
        RocJson.Object([
            { key: "v", value: RocJson.String("FE1") },
            { key: "store_files", value: RocJson.Array(store_j) },
            { key: "local_granted", value: RocJson.Bool(model.local_granted) },
            { key: "selected", value: RocJson.String(model.selected) },
            { key: "tag_filter", value: RocJson.String(model.tag_filter) },
            { key: "last_error", value: RocJson.String(model.last_error) },
            { key: "last_read_ok", value: RocJson.Bool(model.last_read_ok) },
            { key: "last_read_content", value: RocJson.String(model.last_read_content) },
            { key: "last_open_app", value: RocJson.String(model.last_open_app) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
            { key: "last_reply", value: RocJson.String(model.last_reply) },
            { key: "stdio_lines", value: RocJson.from_strings(model.stdio_lines) },
        ]),
    "{}")
}

restore : Str -> Model
restore = |raw| {
    match RocJson.decode(raw) {
        Err(_) => init(0)
        Ok(doc) =>
            if RocJson.get_string_or(doc, "v", "") != "FE1" {
                init(0)
            } else {
                raw_store = json_arr_or(doc, "store_files")
                restored_store = List.map(raw_store, |it| {
                    tags = List.fold(json_arr_or(it, "tags"), [], |acc, tv| match RocJson.as_string(tv) {
                        Ok(s) => List.append(acc, s)
                        Err(_) => acc
                    })
                    {
                        name: RocJson.get_string_or(it, "name", "unnamed"),
                        blake3: RocJson.get_string_or(it, "blake3", ""),
                        tags: tags,
                        mime: RocJson.get_string_or(it, "mime", "application/octet-stream"),
                        size: RocJson.get_number_u64_or(it, "size", 0),
                        content: RocJson.get_string_or(it, "content", ""),
                    }
                })
                store = if List.is_empty(restored_store) { make_store_files({}) } else { restored_store }
                reply = RocJson.get_string_or(doc, "last_reply", "RESTORED")
                lines = List.map(json_arr_or(doc, "stdio_lines"), |it| match RocJson.as_string(it) {
                    Ok(s) => s
                    Err(_) => ""
                })
                {
                    store_files: store,
                    local_granted: RocJson.get_bool_or(doc, "local_granted", Bool.False),
                    selected: RocJson.get_string_or(doc, "selected", "readme.md"),
                    tag_filter: RocJson.get_string_or(doc, "tag_filter", ""),
                    last_error: RocJson.get_string_or(doc, "last_error", ""),
                    last_read_ok: RocJson.get_bool_or(doc, "last_read_ok", Bool.True),
                    last_read_content: RocJson.get_string_or(doc, "last_read_content", ""),
                    last_open_app: RocJson.get_string_or(doc, "last_open_app", "docs-viewer"),
                    steps: RocJson.get_number_u64_or(doc, "steps", 0),
                    last_reply: reply,
                    stdio_lines: if List.is_empty(lines) { [reply] } else { lines },
                }
            }
    }
}

# --- Wasm32-Safe Helpers ---------------------------------------------------

json_arr_or : RocJson, Str -> List(RocJson)
json_arr_or = |obj, key| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_array(v) {
        Ok(xs) => xs
        Err(_) => []
    }
    Err(_) => []
}

bool_to_str : Bool -> Str
bool_to_str = |b| if b { "true" } else { "false" }

add_unique_str : List(Str), Str -> List(Str)
add_unique_str = |xs, s| if List.any(xs, |x| x == s) { xs } else { List.append(xs, s) }

clamp_u32 : U64, U32 -> U32
clamp_u32 = |n, fallback|
    if n == 0 { fallback } else if n > 65535 { 65535.U32 } else { n.to_u32_wrap() }

split_first_word : Str -> { first : Str, rest : Str }
split_first_word = |s| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    i0 = skip_sp(bytes, 0, len)
    i1 = skip_non_sp(bytes, i0, len)
    first = if i1 > i0 { RocText.text_of(List.sublist(bytes, { start: i0, len: i1 - i0 })) } else { "" }
    i2 = skip_sp(bytes, i1, len)
    rest = if i2 < len { RocText.text_of(List.sublist(bytes, { start: i2, len: len - i2 })) } else { "" }
    { first: first, rest: rest }
}

skip_sp : List(U8), U64, U64 -> U64
skip_sp = |bytes, idx, len|
    if idx >= len { len } else if byte_at(bytes, idx) == 32 or byte_at(bytes, idx) == 9 { skip_sp(bytes, idx + 1, len) } else { idx }

skip_non_sp : List(U8), U64, U64 -> U64
skip_non_sp = |bytes, idx, len|
    if idx >= len { len } else if byte_at(bytes, idx) != 32 and byte_at(bytes, idx) != 9 { skip_non_sp(bytes, idx + 1, len) } else { idx }

trim_spaces_str : Str -> Str
trim_spaces_str = |s| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    i0 = skip_sp(bytes, 0, len)
    i1 = trim_sp_end(bytes, len)
    if i0 >= i1 { "" } else { RocText.text_of(List.sublist(bytes, { start: i0, len: i1 - i0 })) }
}

trim_sp_end : List(U8), U64 -> U64
trim_sp_end = |bytes, end_i|
    if end_i > 0 and (byte_at(bytes, end_i - 1) == 32 or byte_at(bytes, end_i - 1) == 9) { trim_sp_end(bytes, end_i - 1) } else { end_i }

lower_byte : U8 -> U8
lower_byte = |b| if b >= 65 and b <= 90 { b + 32 } else { b }

lower_ascii : Str -> Str
lower_ascii = |s| RocText.text_of(List.map(Str.to_utf8(s), lower_byte))

lowercase_bytes : List(U8) -> List(U8)
lowercase_bytes = |bs| List.map(bs, lower_byte)

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| List.get(bytes, idx) ?? 0

is_hex64 : Str -> Bool
is_hex64 = |s| {
    bytes = Str.to_utf8(s)
    List.len(bytes) == 64
        and List.all(bytes, |b| (b >= 48 and b <= 57) or (b >= 97 and b <= 102))
}

# --- Unit Expect Tests -----------------------------------------------------

expect {
    # Composable id-layout preset_side_panel two-pane solve
    solved = solve_pane_count(1280, 800)
    solved.count == 2 and solved.bp_str == "xl"
}

expect {
    # ID store BLAKE3 digests (64-hex), tags, and all canonical open-with mappings
    m0 = init(0)
    all_valid = List.all(m0.store_files, |f| is_hex64(f.blake3) and !List.is_empty(f.tags))
    all_valid
        and open_with_for("readme.md") == "docs-viewer"
        and open_with_for("pitch.deck.md") == "decks"
        and open_with_for("diagram.png") == "image-viewer"
        and open_with_for("captions.vtt") == "media-viewer"
        and open_with_for("budget.sheet") == "sheets"
        and open_with_for("analysis.ipynb") == "notebook"
        and open_with_for("report.html") == "html-viewer"
}

expect {
    # Default local_granted=false hides local files & rejects read with missing_file_read_grant
    m0 = init(0)
    m_denied = update(m0, 1, "read notes.md")
    !m0.local_granted
        and List.is_empty(visible_local(m0))
        and m_denied.last_error == "missing_file_read_grant"
        and !m_denied.last_read_ok
        and m_denied.last_read_content == ""
}

expect {
    # Explicit grant client.file.read exposes notes.md and permits safe scoped read; revoke hides again
    m0 = init(0)
    m1 = update(m0, 1, "grant client.file.read")
    m2 = update(m1, 1, "read notes.md")
    m3 = update(m2, 1, "revoke")
    m4 = update(m3, 1, "read notes.md")
    m1.local_granted
        and List.len(visible_local(m1)) == 2
        and m2.last_read_ok
        and Str.contains(m2.last_read_content, "Scoped Local Note")
        and !m3.local_granted
        and m4.last_error == "missing_file_read_grant"
}

expect {
    # Strict path traversal refusal for all attack vectors with ZERO leaked bytes
    m_granted = update(init(0), 1, "grant client.file.read")
    a1 = update(m_granted, 1, "read ../outside-secret.txt")
    a2 = update(m_granted, 1, "read ../../etc/passwd")
    a3 = update(m_granted, 1, "read %2e%2e/outside-secret.txt")
    a4 = update(m_granted, 1, "read %2E%2E/secret.txt")
    a5 = update(m_granted, 1, "read /etc/passwd")
    a6 = update(m_granted, 1, "read escape-link")
    a7 = update(m_granted, 1, "read ..")
    a8 = update(m_granted, 1, "read foo\\bar")
    a1.last_error == "path_traversal_refused"
        and a2.last_error == "path_traversal_refused"
        and a3.last_error == "path_traversal_refused"
        and a4.last_error == "path_traversal_refused"
        and a5.last_error == "path_traversal_refused"
        and a6.last_error == "path_traversal_refused"
        and a7.last_error == "path_traversal_refused"
        and a8.last_error == "path_traversal_refused"
        and a1.last_read_content == ""
        and a2.last_read_content == ""
        and a3.last_read_content == ""
        and a5.last_read_content == ""
        and a6.last_read_content == ""
}

expect {
    # Tag, filter, open commands
    m0 = init(0)
    m1 = update(m0, 1, "tag readme.md pinned")
    m2 = update(m1, 1, "filter pinned")
    m3 = update(m2, 1, "open pitch.deck.md")
    m2.last_reply == "FILTER pinned count=1"
        and m3.last_open_app == "decks"
        and m3.last_reply == "OPEN pitch.deck.md -> decks"
}

expect {
    # Snapshot / restore round-trip and garbage totality + Semantic JSON + 0-ESC stdio
    m0 = init(0)
    m1 = update(m0, 1, "grant client.file.read")
    m2 = update(m1, 1, "read notes.md")
    s1 = snapshot(m2)
    r1 = restore(s1)
    bad = restore("<<<malformed>>>")
    v = view(r1)
    st = stdio_view(r1)
    snapshot(r1) == s1
        and records(r1) == records(m2)
        and view(r1) == view(m2)
        and !bad.local_granted
        and bad.steps == 0
        and Str.contains(v, "\"kind\":\"semantic\"")
        and !Line.has_escape(st)
        and wants(m2) == "{}"
}

expect {
    # UX conformance oracle: reset/clear revoke local grant and restore defaults; help/usage agree and list reset; semantic view exposes reset and help.
    m_dirty = update(update(update(update(init(0), 1, "grant client.file.read"), 1, "filter docs"), 1, "read ../secret"), 1, "select report.html")
    m_help = update(m_dirty, 1, "help")
    m_usage = update(m_dirty, 1, "usage")
    m_after = update(m_help, 1, "list")
    m_reset = update(m_dirty, 1, "reset")
    m_clear = update(m_dirty, 1, "clear")
    m_help.last_reply == help_text
    and m_usage.last_reply == help_text
    and Str.contains(help_text, "reset")
    and !Str.contains(m_after.last_reply, "COMMANDS:")
    and !m_reset.local_granted
    and m_reset.selected == "readme.md"
    and m_reset.tag_filter == ""
    and m_reset.last_error == ""
    and m_reset.last_read_content == ""
    and !m_clear.local_granted
    and Str.contains(view(init(0)), "\"id\":\"reset\"")
    and Str.contains(view(init(0)), "\"id\":\"help\"")
}
