import lib.Ui
import lib.Line
import lib.RocJson
import layout.Layout

## Pure Embed-Only Recursive Layout Meta-App.
##
## Manages all 12 built-in presets, recursive nesting (Split/Grid/SidePanel/Tabs),
## multi-page XL/LG/MD/SM responsive breakpoint splitting, opaque Embed slot
## assignment (`{ slot_id, app_id, session_id }`), and persistent background
## session tracking across layout & viewport switches.
##
## Strictly Pure: zero capabilities, zero `RocCap`, zero `plaza_wants`.

SessionEntry : {
    slot_id : Str,
    app_id : Str,
    session_id : Str,
    title : Str,
    status : Str,
}

Model : {
    preset_name : Str,
    tree_json : Str,
    breakpoint : Str,
    active_page : U64,
    focused_slot : Str,
    sessions : List(SessionEntry),
    steps : U64,
    last_msg : Str,
}

App := {}.{
    State : Model

    ## Pure `roc-world` program (`platform-pure.roc` — NO `wants`!).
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

    ## `roc-stdio` line-oriented program (zero ESC bytes).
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

init : U64 -> Model
init = |_seed| {
    root = Layout.preset_id_default_home
    tree_json = Layout.encode(root)
    leaves = Layout.collect_slots(root)
    sessions = List.map(leaves, |lf| {
        slot_id: lf.slot_id,
        app_id: if lf.app_id == "" { "empty" } else { lf.app_id },
        session_id: if lf.session_id == "" { "sess_${lf.slot_id}" } else { lf.session_id },
        title: if lf.title == "" { lf.slot_id } else { lf.title },
        status: "foreground",
    })
    {
        preset_name: "id_default_home",
        tree_json: tree_json,
        breakpoint: "xl",
        active_page: 0,
        focused_slot: "explore_graph",
        sessions: sessions,
        steps: 0,
        last_msg: "READY preset=id_default_home bp=xl mode=embed purity=pure",
    }
}

wants : Model -> Str
wants = |_model| "{}"

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    clean = Line.format_line(raw_ev)
    if clean == "" {
        model
    } else if Str.starts_with(clean, "preset:") {
        name = drop_prefix_bytes(clean, 7)
        apply_preset(model, name)
    } else if Str.starts_with(clean, "assign:") {
        rest = drop_prefix_bytes(clean, 7)
        parts = split_char_bytes(Str.to_utf8(rest), 58)
        slot_id = bytes_to_str(List.get(parts, 0) ?? [])
        app_id = bytes_to_str(List.get(parts, 1) ?? [])
        apply_assign(model, slot_id, app_id)
    } else if Str.starts_with(clean, "nest:") {
        rest = drop_prefix_bytes(clean, 5)
        parts = split_char_bytes(Str.to_utf8(rest), 58)
        slot_id = bytes_to_str(List.get(parts, 0) ?? [])
        preset_nm = bytes_to_str(List.get(parts, 1) ?? [])
        apply_nest(model, slot_id, preset_nm)
    } else {
        cmd = Line.parse_line(clean)
        match cmd.command {
            "preset" => {
                name = Line.arg(cmd, 0) ?? "id_default_home"
                apply_preset(model, name)
            }
            "assign" => {
                slot_id = Line.arg(cmd, 0) ?? ""
                app_id = Line.arg(cmd, 1) ?? ""
                apply_assign(model, slot_id, app_id)
            }
            "launch" => {
                slot_id = Line.arg(cmd, 0) ?? ""
                app_id = Line.arg(cmd, 1) ?? ""
                apply_assign(model, slot_id, app_id)
            }
            "nest" => {
                slot_id = Line.arg(cmd, 0) ?? ""
                preset_nm = Line.arg(cmd, 1) ?? "split_h"
                apply_nest(model, slot_id, preset_nm)
            }
            "breakpoint" => {
                bp_str = Line.arg(cmd, 0) ?? "xl"
                apply_breakpoint(model, bp_str)
            }
            "bp" => {
                bp_str = Line.arg(cmd, 0) ?? "xl"
                apply_breakpoint(model, bp_str)
            }
            "resize" => {
                w_str = Line.arg(cmd, 0) ?? "1280"
                w = parse_u32_or(w_str, 1280.U32)
                bp = if w >= 200.U32 {
                    Layout.breakpoint_px(w)
                } else {
                    Layout.breakpoint_cols(w)
                }
                apply_breakpoint(model, bp_to_str(bp))
            }
            "page" => {
                idx_str = Line.arg(cmd, 0) ?? "0"
                idx = parse_u64_or(idx_str, 0)
                apply_page(model, idx)
            }
            "next_page" => apply_page(model, model.active_page + 1)
            "prev_page" => {
                prev = if model.active_page > 0 { model.active_page - 1 } else { 0 }
                apply_page(model, prev)
            }
            "focus" => {
                slot_id = Line.arg(cmd, 0) ?? model.focused_slot
                {
                    preset_name: model.preset_name,
                    tree_json: model.tree_json,
                    breakpoint: model.breakpoint,
                    active_page: model.active_page,
                    focused_slot: slot_id,
                    sessions: model.sessions,
                    steps: model.steps + 1,
                    last_msg: "FOCUS slot=${slot_id}",
                }
            }
            "step" => {
                next_steps = model.steps + 1
                {
                    preset_name: model.preset_name,
                    tree_json: model.tree_json,
                    breakpoint: model.breakpoint,
                    active_page: model.active_page,
                    focused_slot: model.focused_slot,
                    sessions: model.sessions,
                    steps: next_steps,
                    last_msg: "STEP ${U64.to_str(next_steps)}",
                }
            }
            "presets" => {
                names = Str.join_with(Layout.preset_names, ",")
                {
                    preset_name: model.preset_name,
                    tree_json: model.tree_json,
                    breakpoint: model.breakpoint,
                    active_page: model.active_page,
                    focused_slot: model.focused_slot,
                    sessions: model.sessions,
                    steps: model.steps + 1,
                    last_msg: "PRESETS ${names}",
                }
            }
            "sessions" => {
                fg = List.count_if(model.sessions, |s| s.status == "foreground")
                bg = List.count_if(model.sessions, |s| s.status == "background")
                {
                    preset_name: model.preset_name,
                    tree_json: model.tree_json,
                    breakpoint: model.breakpoint,
                    active_page: model.active_page,
                    focused_slot: model.focused_slot,
                    sessions: model.sessions,
                    steps: model.steps + 1,
                    last_msg: "SESSIONS total=${U64.to_str(List.len(model.sessions))} fg=${U64.to_str(fg)} bg=${U64.to_str(bg)}",
                }
            }
            "quit" => {
                {
                    preset_name: model.preset_name,
                    tree_json: model.tree_json,
                    breakpoint: model.breakpoint,
                    active_page: model.active_page,
                    focused_slot: model.focused_slot,
                    sessions: model.sessions,
                    steps: model.steps + 1,
                    last_msg: "BYE",
                }
            }
            _ => {
                {
                    preset_name: model.preset_name,
                    tree_json: model.tree_json,
                    breakpoint: model.breakpoint,
                    active_page: model.active_page,
                    focused_slot: model.focused_slot,
                    sessions: model.sessions,
                    steps: model.steps + 1,
                    last_msg: "OK ev=${clean}",
                }
            }
        }
    }
}

apply_preset : Model, Str -> Model
apply_preset = |model, raw_name| {
    norm = lowercase_ascii(raw_name)
    match Layout.preset(norm) {
        Err(_) => {
            {
                preset_name: model.preset_name,
                tree_json: model.tree_json,
                breakpoint: model.breakpoint,
                active_page: model.active_page,
                focused_slot: model.focused_slot,
                sessions: model.sessions,
                steps: model.steps + 1,
                last_msg: "ERR unknown_preset=${norm}",
            }
        }
        Ok(new_node) => {
            canonical = if norm == "id-default-home" { "id_default_home" } else { norm }
            new_tree_json = Layout.encode(new_node)
            leaves = Layout.collect_slots(new_node)
            pages = Layout.split_for_breakpoint(new_node, parse_bp(model.breakpoint))
            active_slots = active_slot_ids_for_page(pages, 0)
            merged_sessions = merge_sessions(model.sessions, leaves, active_slots)
            first_focus = match List.first(active_slots) {
                Ok(sid) => sid
                Err(_) => model.focused_slot
            }
            {
                preset_name: canonical,
                tree_json: new_tree_json,
                breakpoint: model.breakpoint,
                active_page: 0,
                focused_slot: first_focus,
                sessions: merged_sessions,
                steps: model.steps + 1,
                last_msg: "PRESET ${canonical} slots=${U64.to_str(List.len(leaves))} sessions=${U64.to_str(List.len(merged_sessions))}",
            }
        }
    }
}

apply_assign : Model, Str, Str -> Model
apply_assign = |model, slot_id, app_id| {
    if slot_id == "" or app_id == "" {
        {
            preset_name: model.preset_name,
            tree_json: model.tree_json,
            breakpoint: model.breakpoint,
            active_page: model.active_page,
            focused_slot: model.focused_slot,
            sessions: model.sessions,
            steps: model.steps + 1,
            last_msg: "ERR assign requires slot_id and app_id",
        }
    } else {
        existing_sid = find_session_id(model.sessions, slot_id)
        sid = if existing_sid == "" { "sess_${slot_id}_${app_id}" } else { existing_sid }
        updated_tree = match RocJson.decode(model.tree_json) {
            Ok(jval) => {
                rewritten = encode_json_safe(json_rewrite_leaf_app(jval, slot_id, app_id, sid, 0))
                match Layout.decode(rewritten) {
                    Ok(valid_node) => Layout.encode(valid_node)
                    Err(_) => model.tree_json
                }
            }
            Err(_) => model.tree_json
        }
        updated_sessions = upsert_session(model.sessions, {
            slot_id: slot_id,
            app_id: app_id,
            session_id: sid,
            title: app_id,
            status: "foreground",
        })
        {
            preset_name: model.preset_name,
            tree_json: updated_tree,
            breakpoint: model.breakpoint,
            active_page: model.active_page,
            focused_slot: slot_id,
            sessions: updated_sessions,
            steps: model.steps + 1,
            last_msg: "ASSIGN slot=${slot_id} app=${app_id} session=${sid} mode=embed",
        }
    }
}

apply_nest : Model, Str, Str -> Model
apply_nest = |model, slot_id, preset_nm| {
    norm = lowercase_ascii(preset_nm)
    match Layout.preset(norm) {
        Err(_) => {
            {
                preset_name: model.preset_name,
                tree_json: model.tree_json,
                breakpoint: model.breakpoint,
                active_page: model.active_page,
                focused_slot: model.focused_slot,
                sessions: model.sessions,
                steps: model.steps + 1,
                last_msg: "ERR unknown_preset=${norm}",
            }
        }
        Ok(sub_node) => {
            sub_json_str = Layout.encode(sub_node)
            match (RocJson.decode(model.tree_json), RocJson.decode(sub_json_str)) {
                (Ok(root_j), Ok(sub_j)) => {
                    prefixed_j = json_prefix_slots(sub_j, slot_id, 0)
                    replaced_str = encode_json_safe(json_replace_leaf(root_j, slot_id, prefixed_j, 0))
                    match Layout.decode(replaced_str) {
                        Err(_) => model
                        Ok(next_root) => {
                            next_json = Layout.encode(next_root)
                            leaves = Layout.collect_slots(next_root)
                            pages = Layout.split_for_breakpoint(next_root, parse_bp(model.breakpoint))
                            clamped_page = clamp_page(model.active_page, List.len(pages))
                            active_slots = active_slot_ids_for_page(pages, clamped_page)
                            merged = merge_sessions(model.sessions, leaves, active_slots)
                            {
                                preset_name: "${model.preset_name}+${norm}",
                                tree_json: next_json,
                                breakpoint: model.breakpoint,
                                active_page: clamped_page,
                                focused_slot: model.focused_slot,
                                sessions: merged,
                                steps: model.steps + 1,
                                last_msg: "NEST slot=${slot_id} preset=${norm} slots=${U64.to_str(List.len(leaves))}",
                            }
                        }
                    }
                }
                _ => model
            }
        }
    }
}

apply_breakpoint : Model, Str -> Model
apply_breakpoint = |model, bp_str| {
    norm = normalize_bp(bp_str)
    bp = parse_bp(norm)
    root = decode_root_or_default(model.tree_json)
    pages = Layout.split_for_breakpoint(root, bp)
    clamped = clamp_page(model.active_page, List.len(pages))
    active_slots = active_slot_ids_for_page(pages, clamped)
    updated_sessions = reclassify_sessions(model.sessions, active_slots)
    {
        preset_name: model.preset_name,
        tree_json: model.tree_json,
        breakpoint: norm,
        active_page: clamped,
        focused_slot: model.focused_slot,
        sessions: updated_sessions,
        steps: model.steps + 1,
        last_msg: "BREAKPOINT ${norm} pages=${U64.to_str(List.len(pages))} active_page=${U64.to_str(clamped)}",
    }
}

apply_page : Model, U64 -> Model
apply_page = |model, target_idx| {
    root = decode_root_or_default(model.tree_json)
    pages = Layout.split_for_breakpoint(root, parse_bp(model.breakpoint))
    clamped = clamp_page(target_idx, List.len(pages))
    active_slots = active_slot_ids_for_page(pages, clamped)
    updated_sessions = reclassify_sessions(model.sessions, active_slots)
    {
        preset_name: model.preset_name,
        tree_json: model.tree_json,
        breakpoint: model.breakpoint,
        active_page: clamped,
        focused_slot: model.focused_slot,
        sessions: updated_sessions,
        steps: model.steps + 1,
        last_msg: "PAGE ${U64.to_str(clamped)}/${U64.to_str(List.len(pages))}",
    }
}

# --- Views (Semantic JSON v1 & Escape-Free Stdio) ---

view : Model -> Str
view = |model| layout(model, 1280, 800)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    eff_w = if width == 0 { 1280.U32 } else { width.to_u32_wrap() }
    eff_h = if height == 0 { 800.U32 } else { height.to_u32_wrap() }
    bp = if width > 0 and width != 1280 {
        if eff_w >= 200.U32 { Layout.breakpoint_px(eff_w) } else { Layout.breakpoint_cols(eff_w) }
    } else {
        parse_bp(model.breakpoint)
    }
    root = decode_root_or_default(model.tree_json)
    pages = Layout.split_for_breakpoint(root, bp)
    page_idx = clamp_page(model.active_page, List.len(pages))
    cur_page = List.get(pages, page_idx) ?? { id: "workspace", label: "Workspace", root: root }
    solved = Layout.solve(cur_page.root, { x: 0.U32, y: 0.U32, width: eff_w, height: eff_h })

    page_tabs = List.map_with_index(pages, |p, i| {
        Ui.tab(p.label, i == page_idx, "page ${U64.to_str(i)}")
    })

    slot_nodes = List.map(solved, |s| {
        app_id = if s.app_id == "" { "empty" } else { s.app_id }
        bounds = "${U32.to_str(s.rect.x)},${U32.to_str(s.rect.y)} ${U32.to_str(s.rect.width)}x${U32.to_str(s.rect.height)}"
        Ui.panel("${s.title} (${s.slot_id})", [
            Ui.text("slot=${s.slot_id} app=${app_id} session=${s.session_id} rect=${bounds}"),
            Ui.embed_slot({
                kind: "app",
                app_id: app_id,
                slot: s.slot_id,
                mode: "embed",
                src: "/${app_id}",
                caps: [],
                fallback: "Embedded ${app_id} in ${s.slot_id} (${s.session_id})",
            }),
        ])
    })

    bg_sessions = List.keep_if(model.sessions, |s| s.status == "background")
    bg_items = if List.is_empty(bg_sessions) {
        [Ui.item_text("No background sessions")]
    } else {
        List.map(bg_sessions, |s| Ui.item_text("${s.session_id} (${s.app_id}@${s.slot_id}) [background]"))
    }

    doc = Ui.doc(
        "Layout Workspace (${model.preset_name})",
        Ui.document([
            Ui.page("Layout: ${model.preset_name}", [
                Ui.heading(1, "Pure Embed Layout Compositor"),
                Ui.status_bar_text("Workspace", "preset=${model.preset_name} bp=${bp_to_str(bp)} page=${cur_page.id} (${U64.to_str(page_idx + 1)}/${U64.to_str(List.len(pages))}) sessions=${U64.to_str(List.len(model.sessions))} purity=pure"),
                Ui.tabs("Pages", page_tabs),
                Ui.section("Active Embed Slots", slot_nodes),
                Ui.section("Background Sessions", [Ui.list("unordered", bg_items)]),
                Ui.note(model.last_msg),
            ]),
        ]),
        [
            Ui.action("preset_home", "preset:id_default_home", "Home"),
            Ui.action("preset_quarters", "preset:quarters", "Quarters"),
            Ui.action("preset_single", "preset:single", "Single"),
            Ui.action("next_page", "next_page", "Next Page"),
        ],
    )
    Ui.render_json(doc)
}

stdio_view : Model -> Str
stdio_view = |model| {
    root = decode_root_or_default(model.tree_json)
    pages = Layout.split_for_breakpoint(root, parse_bp(model.breakpoint))
    page_idx = clamp_page(model.active_page, List.len(pages))
    cur_page = List.get(pages, page_idx) ?? { id: "workspace", label: "Workspace", root: root }
    solved = Layout.solve(cur_page.root, { x: 0.U32, y: 0.U32, width: 120.U32, height: 40.U32 })
    slot_lines = List.map(solved, |s| {
        app_id = if s.app_id == "" { "empty" } else { s.app_id }
        "  SLOT ${s.slot_id} app=${app_id} session=${s.session_id} mode=embed rect=${U32.to_str(s.rect.x)},${U32.to_str(s.rect.y)},${U32.to_str(s.rect.width)}x${U32.to_str(s.rect.height)}"
    })
    page_ids = Str.join_with(List.map(pages, |p| p.id), ",")
    bg_count = List.count_if(model.sessions, |s| s.status == "background")
    header = [
        "LAYOUT preset=${model.preset_name} bp=${model.breakpoint} purity=pure mode=embed",
        "PAGES [${page_ids}] active=${cur_page.id} (${U64.to_str(page_idx + 1)}/${U64.to_str(List.len(pages))}) bg_sessions=${U64.to_str(bg_count)}",
        model.last_msg,
    ]
    Line.format_lines(List.concat(header, slot_lines))
}

records : Model -> Str
records = |model| {
    root = decode_root_or_default(model.tree_json)
    pages = Layout.split_for_breakpoint(root, parse_bp(model.breakpoint))
    fg_count = List.count_if(model.sessions, |s| s.status == "foreground")
    bg_count = List.count_if(model.sessions, |s| s.status == "background")
    sessions_json = List.map(model.sessions, |s| {
        RocJson.Object([
            { key: "slot_id", value: RocJson.String(s.slot_id) },
            { key: "app_id", value: RocJson.String(s.app_id) },
            { key: "session_id", value: RocJson.String(s.session_id) },
            { key: "status", value: RocJson.String(s.status) },
            { key: "mode", value: RocJson.String("embed") },
        ])
    })
    pages_json = List.map(pages, |p| RocJson.String(p.id))
    encode_json_safe(
        RocJson.Object([
            { key: "app_id", value: RocJson.String("layout") },
            { key: "purity", value: RocJson.String("pure") },
            { key: "composition_mode", value: RocJson.String("embed") },
            { key: "preset", value: RocJson.String(model.preset_name) },
            { key: "breakpoint", value: RocJson.String(model.breakpoint) },
            { key: "active_page", value: RocJson.Number(U64.to_str(model.active_page)) },
            { key: "pages", value: RocJson.Array(pages_json) },
            { key: "focused_slot", value: RocJson.String(model.focused_slot) },
            { key: "foreground_count", value: RocJson.Number(U64.to_str(fg_count)) },
            { key: "background_count", value: RocJson.Number(U64.to_str(bg_count)) },
            { key: "total_sessions", value: RocJson.Number(U64.to_str(List.len(model.sessions))) },
            { key: "sessions", value: RocJson.Array(sessions_json) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
        ]),
    )
}

snapshot : Model -> Str
snapshot = |model| {
    sessions_json = List.map(model.sessions, |s| {
        RocJson.Object([
            { key: "slot_id", value: RocJson.String(s.slot_id) },
            { key: "app_id", value: RocJson.String(s.app_id) },
            { key: "session_id", value: RocJson.String(s.session_id) },
            { key: "title", value: RocJson.String(s.title) },
            { key: "status", value: RocJson.String(s.status) },
        ])
    })
    encode_json_safe(
        RocJson.Object([
            { key: "v", value: RocJson.Number("1") },
            { key: "preset_name", value: RocJson.String(model.preset_name) },
            { key: "tree_json", value: RocJson.String(model.tree_json) },
            { key: "breakpoint", value: RocJson.String(model.breakpoint) },
            { key: "active_page", value: RocJson.Number(U64.to_str(model.active_page)) },
            { key: "focused_slot", value: RocJson.String(model.focused_slot) },
            { key: "sessions", value: RocJson.Array(sessions_json) },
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
            preset_name = json_str_or(obj, "preset_name", "")
            tree_json = json_str_or(obj, "tree_json", "")
            if preset_name == "" or tree_json == "" {
                init(0)
            } else {
                match Layout.decode(tree_json) {
                    Err(_) => init(0)
                    Ok(_) => {
                        breakpoint = normalize_bp(json_str_or(obj, "breakpoint", "xl"))
                        active_page = json_u64_or(obj, "active_page", 0)
                        focused_slot = json_str_or(obj, "focused_slot", "main")
                        steps = json_u64_or(obj, "steps", 0)
                        last_msg = json_str_or(obj, "last_msg", "RESTORED")
                        sessions = decode_sessions(obj)
                        {
                            preset_name: preset_name,
                            tree_json: tree_json,
                            breakpoint: breakpoint,
                            active_page: active_page,
                            focused_slot: focused_slot,
                            sessions: sessions,
                            steps: steps,
                            last_msg: last_msg,
                        }
                    }
                }
            }
        }
    }
}

# --- Tree Transformation (via Nominal RocJson AST) & Session Helpers ---

decode_root_or_default = |tree_json| match Layout.decode(tree_json) {
    Ok(node) => node
    Err(_) => Layout.preset_id_default_home
}

json_rewrite_leaf_app : RocJson, Str, Str, Str, U64 -> RocJson
json_rewrite_leaf_app = |jval, target_slot, app_id, session_id, depth| {
    if depth >= 64 {
        jval
    } else {
        match jval {
            Object(fields) => {
                kind = json_str_or(jval, "kind", "")
                slot = json_str_or(jval, "slot_id", "")
                if kind == "leaf" and slot == target_slot {
                    updated = List.map(fields, |f| {
                        if f.key == "app_id" {
                            { key: "app_id", value: RocJson.String(app_id) }
                        } else if f.key == "session_id" {
                            { key: "session_id", value: RocJson.String(session_id) }
                        } else if f.key == "mode" {
                            { key: "mode", value: RocJson.String("embed") }
                        } else {
                            f
                        }
                    })
                    RocJson.Object(updated)
                } else {
                    mapped = List.map(fields, |f| {
                        { key: f.key, value: json_rewrite_leaf_app(f.value, target_slot, app_id, session_id, depth + 1) }
                    })
                    RocJson.Object(mapped)
                }
            }
            Array(items) => RocJson.Array(List.map(items, |it| json_rewrite_leaf_app(it, target_slot, app_id, session_id, depth + 1)))
            _ => jval
        }
    }
}

json_replace_leaf : RocJson, Str, RocJson, U64 -> RocJson
json_replace_leaf = |jval, target_slot, replacement, depth| {
    if depth >= 64 {
        jval
    } else {
        match jval {
            Object(fields) => {
                kind = json_str_or(jval, "kind", "")
                slot = json_str_or(jval, "slot_id", "")
                if kind == "leaf" and slot == target_slot {
                    replacement
                } else {
                    mapped = List.map(fields, |f| {
                        { key: f.key, value: json_replace_leaf(f.value, target_slot, replacement, depth + 1) }
                    })
                    RocJson.Object(mapped)
                }
            }
            Array(items) => RocJson.Array(List.map(items, |it| json_replace_leaf(it, target_slot, replacement, depth + 1)))
            _ => jval
        }
    }
}

json_prefix_slots : RocJson, Str, U64 -> RocJson
json_prefix_slots = |jval, prefix, depth| {
    if depth >= 64 {
        jval
    } else {
        match jval {
            Object(fields) => {
                kind = json_str_or(jval, "kind", "")
                mapped = List.map(fields, |f| {
                    if kind == "leaf" and f.key == "slot_id" {
                        old_s = match f.value {
                            String(s) => s
                            _ => "slot"
                        }
                        { key: "slot_id", value: RocJson.String("${prefix}_${old_s}") }
                    } else if kind == "leaf" and f.key == "session_id" {
                        old_s = match f.value {
                            String(s) => s
                            _ => "sess"
                        }
                        { key: "session_id", value: RocJson.String("${prefix}_${old_s}") }
                    } else if f.key == "id" {
                        old_id = match f.value {
                            String(s) => s
                            _ => "tab"
                        }
                        { key: "id", value: RocJson.String("${prefix}_${old_id}") }
                    } else {
                        { key: f.key, value: json_prefix_slots(f.value, prefix, depth + 1) }
                    }
                })
                RocJson.Object(mapped)
            }
            Array(items) => RocJson.Array(List.map(items, |it| json_prefix_slots(it, prefix, depth + 1)))
            _ => jval
        }
    }
}

active_slot_ids_for_page = |pages, idx| {
    match List.get(pages, idx) {
        Ok(p) => List.map(Layout.collect_slots(p.root), |lf| lf.slot_id)
        Err(_) => []
    }
}

merge_sessions = |existing, new_leaves, active_slots| {
    # Background all existing sessions that are not in active_slots, preserving them alive!
    updated_existing = List.map(existing, |s| {
        st = if List.any(active_slots, |a| a == s.slot_id) { "foreground" } else { "background" }
        { slot_id: s.slot_id, app_id: s.app_id, session_id: s.session_id, title: s.title, status: st }
    })
    List.fold(new_leaves, updated_existing, |acc, lf| {
        if List.any(acc, |s| s.slot_id == lf.slot_id) {
            acc
        } else {
            st = if List.any(active_slots, |a| a == lf.slot_id) { "foreground" } else { "background" }
            List.append(acc, {
                slot_id: lf.slot_id,
                app_id: if lf.app_id == "" { "empty" } else { lf.app_id },
                session_id: if lf.session_id == "" { "sess_${lf.slot_id}" } else { lf.session_id },
                title: if lf.title == "" { lf.slot_id } else { lf.title },
                status: st,
            })
        }
    })
}

reclassify_sessions : List(SessionEntry), List(Str) -> List(SessionEntry)
reclassify_sessions = |sessions, active_slots| {
    List.map(sessions, |s| {
        st = if List.any(active_slots, |a| a == s.slot_id) { "foreground" } else { "background" }
        { slot_id: s.slot_id, app_id: s.app_id, session_id: s.session_id, title: s.title, status: st }
    })
}

upsert_session : List(SessionEntry), SessionEntry -> List(SessionEntry)
upsert_session = |sessions, entry| {
    if List.any(sessions, |s| s.slot_id == entry.slot_id) {
        List.map(sessions, |s| if s.slot_id == entry.slot_id { entry } else { s })
    } else {
        List.append(sessions, entry)
    }
}

find_session_id : List(SessionEntry), Str -> Str
find_session_id = |sessions, slot_id| {
    List.fold(sessions, "", |found, s| {
        if found != "" { found } else if s.slot_id == slot_id { s.session_id } else { "" }
    })
}

clamp_page : U64, U64 -> U64
clamp_page = |idx, count| {
    if count == 0 {
        0
    } else if idx >= count {
        count - 1
    } else {
        idx
    }
}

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
            slot_id: json_str_or(it, "slot_id", "main"),
            app_id: json_str_or(it, "app_id", "empty"),
            session_id: json_str_or(it, "session_id", "sess_main"),
            title: json_str_or(it, "title", "Main"),
            status: json_str_or(it, "status", "foreground"),
        })
        Err(_) => []
    }
    Err(_) => []
}

# --- Wasm32-safe helpers ---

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

drop_prefix_bytes : Str, U64 -> Str
drop_prefix_bytes = |s, n| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    if n >= len { "" } else { bytes_to_str(List.sublist(bytes, { start: n, len: len - n })) }
}

split_char_bytes : List(U8), U8 -> List(List(U8))
split_char_bytes = |bytes, delim| split_char_loop(bytes, delim, 0, List.len(bytes), [], [])

split_char_loop : List(U8), U8, U64, U64, List(U8), List(List(U8)) -> List(List(U8))
split_char_loop = |bytes, delim, idx, len, cur, acc| {
    if idx >= len {
        List.append(acc, cur)
    } else {
        b = List.get(bytes, idx) ?? 0
        if b == delim {
            split_char_loop(bytes, delim, idx + 1, len, [], List.append(acc, cur))
        } else {
            split_char_loop(bytes, delim, idx + 1, len, List.append(cur, b), acc)
        }
    }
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
    m0.preset_name == "id_default_home"
    and List.len(m0.sessions) == 5
    and Str.contains(view(m0), "\"kind\":\"semantic\"")
    and Str.contains(view(m0), "\"mode\":\"embed\"")
    and Str.contains(records(m0), "\"purity\":\"pure\"")
}

expect {
    # Switching presets preserves all 5 original home sessions in background while adding new slots
    m0 = init(0)
    m1 = update(m0, 1, "preset:quarters")
    m2 = update(m1, 1, "assign top_left chess")
    m3 = update(m2, 1, "preset:single")
    bg_count = List.count_if(m3.sessions, |s| s.status == "background")
    has_chess = List.any(m3.sessions, |s| s.app_id == "chess" and s.status == "background")
    m1.preset_name == "quarters" and bg_count >= 5 and has_chess
}

expect {
    # Recursive nesting replaces a leaf slot with a nested split/grid
    m0 = update(init(0), 1, "preset:split_h")
    m1 = update(m0, 1, "nest right quarters")
    List.len(Layout.collect_slots(decode_root_or_default(m1.tree_json))) == 5
}

expect {
    # Responsive SM breakpoint splits id_default_home into 5 pages preserving all sessions
    m0 = init(0)
    m1 = update(m0, 1, "breakpoint sm")
    m2 = update(m1, 1, "next_page")
    Str.contains(records(m1), "\"explore_graph\",\"stream\",\"discover\",\"apps\",\"qotd\"")
    and m2.active_page == 1
    and List.len(m2.sessions) == 5
}

expect {
    # Snapshot / restore round-trip and total malformed restore
    m1 = update(update(init(0), 1, "preset:quarters"), 1, "assign top_left docs-viewer")
    rt = restore(snapshot(m1))
    bad = restore("<<<not-json>>>")
    snapshot(rt) == snapshot(m1)
    and view(rt) == view(m1)
    and bad.preset_name == "id_default_home"
}
