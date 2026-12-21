import lib.Ui
import lib.Line
import lib.RocJson
import layout.Layout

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
                steps: next_steps,
                last_msg: "STEP ${U64.to_str(next_steps)} restarts=${U64.to_str(model.restarts)}",
            }
        }
        "quit" => {
            {
                active_page: model.active_page,
                breakpoint: model.breakpoint,
                drawer_open: model.drawer_open,
                restarts: model.restarts,
                sessions: model.sessions,
                next_session_num: model.next_session_num,
                qotd: model.qotd,
                stream_entries: model.stream_entries,
                steps: model.steps + 1,
                last_msg: "BYE restarts=${U64.to_str(model.restarts)}",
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
                steps: model.steps + 1,
                last_msg: "PAGE: ${page_name(model.active_page)} restarts=${U64.to_str(model.restarts)}",
            }
        }
    }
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
    encode_json_safe(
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
        ]),
    )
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
    encode_json_safe(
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
        ]),
    )
}

restore : Str -> Model
restore = |raw| {
    match RocJson.decode(raw) {
        Err(_) => init(0)
        Ok(obj) => {
            ver = json_u64_or(obj, "v", 0)
            if ver != 1 {
                init(0)
            } else {
                base = init(0)
                active_page_raw = json_u64_or(obj, "active_page", 0)
                active_page = if active_page_raw > 4 { 0 } else { active_page_raw }
                breakpoint = normalize_bp(json_str_or(obj, "breakpoint", "xl"))
                drawer_open = json_bool_or(obj, "drawer_open", Bool.False)
                restarts = json_u64_or(obj, "restarts", 0)
                sessions_dec = decode_sessions(obj)
                sessions = if List.is_empty(sessions_dec) { base.sessions } else { sessions_dec }
                next_session_num = json_u64_or(obj, "next_session_num", base.next_session_num)
                qotd = json_str_or(obj, "qotd", base.qotd)
                entries_dec = decode_str_list(obj, "stream_entries")
                stream_entries = if List.is_empty(entries_dec) { base.stream_entries } else { entries_dec }
                steps = json_u64_or(obj, "steps", 0)
                last_msg = json_str_or(obj, "last_msg", base.last_msg)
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
            session_id: json_str_or(it, "session_id", "sess-initial-1"),
            slot_id: json_str_or(it, "slot_id", "slot-1"),
            app_id: json_str_or(it, "app_id", "docs-viewer"),
            counter: json_u64_or(it, "counter", 1),
            restarts: json_u64_or(it, "restarts", 0),
            status: json_str_or(it, "status", "foreground"),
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

encode_json_safe : RocJson -> Str
encode_json_safe = |val| match RocJson.encode(val) {
    Ok(s) => s
    Err(_) => "{}"
}

json_str_or : RocJson, Str, Str -> Str
json_str_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_string(v) {
        Ok(s) => s
        Err(_) => fallback
    }
    Err(_) => fallback
}

json_u64_or : RocJson, Str, U64 -> U64
json_u64_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_number(v) {
        Ok(s) => parse_u64_or(s, fallback)
        Err(_) => fallback
    }
    Err(_) => fallback
}

json_bool_or : RocJson, Str, Bool -> Bool
json_bool_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_bool(v) {
        Ok(b) => b
        Err(_) => fallback
    }
    Err(_) => fallback
}

parse_u64_or : Str, U64 -> U64
parse_u64_or = |s, fallback| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    if len == 0 {
        fallback
    } else {
        parse_u64_loop(bytes, 0, len, 0, fallback)
    }
}

parse_u64_loop : List(U8), U64, U64, U64, U64 -> U64
parse_u64_loop = |bytes, idx, len, acc, fallback| {
    if idx >= len {
        acc
    } else {
        b = List.get(bytes, idx) ?? 0
        if b >= 48 and b <= 57 {
            parse_u64_loop(bytes, idx + 1, len, acc * 10 + (b - 48).to_u64(), fallback)
        } else {
            fallback
        }
    }
}

parse_u32_or : Str, U32 -> U32
parse_u32_or = |s, fallback| parse_u64_or(s, fallback.to_u64()).to_u32_wrap()

lowercase_ascii : Str -> Str
lowercase_ascii = |s| {
    bytes = Str.to_utf8(s)
    bytes_to_str(List.map(bytes, |b| if b >= 65 and b <= 90 { b + 32 } else { b }))
}

bytes_to_str : List(U8) -> Str
bytes_to_str = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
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
