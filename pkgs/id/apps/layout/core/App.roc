import primitives.Primitives
import lib.Ui
import lib.Line
import lib.RocJson
import layout.Layout
import lib.RocText
import primitives.OptionalCap

## Pure Embed-Only Recursive Layout Meta-App.
##
## Manages all 12 built-in presets, recursive nesting (Split/Grid/SidePanel/Tabs),
## multi-page XL/LG/MD/SM responsive breakpoint splitting, opaque Embed slot
## assignment (`{ slot_id, app_id, session_id }`), and persistent background
## session tracking across layout & viewport switches.
##
## Strictly Pure: zero capabilities, zero `RocCap`, zero `plaza_wants`.
##
## Arcade challenge (`challenge`, `answer <n>` or a bare number, `hint`,
## `next`, `help`): 5 escalating rounds of deterministic questions about the
## built-in layout described in each prompt, with answers computed in code
## from the `Layout` presets. The view and stdio replies carry a
## `[Challenge] [Hint] [Next] [Help]` button row and the challenge HUD.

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
    challenge_active : Bool,
    challenge_set : U64,
    challenge_round : U64,
    challenge_score : I64,
    challenge_banked : I64,
    challenge_tries : U64,
    challenge_streak : U64,
    challenge_hint_used : Bool,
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
        challenge_active: Bool.False,
        challenge_set: 0,
        challenge_round: 0,
        challenge_score: 0,
        challenge_banked: 0,
        challenge_tries: 3,
        challenge_streak: 0,
        challenge_hint_used: Bool.False,
    }
}

wants : Model -> Str
wants = |_model| OptionalCap.fallback_on_refused(Unavailable, "{}")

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
        slot_id = RocText.text_of(List.get(parts, 0) ?? [])
        app_id = RocText.text_of(List.get(parts, 1) ?? [])
        apply_assign(model, slot_id, app_id)
    } else if Str.starts_with(clean, "nest:") {
        rest = drop_prefix_bytes(clean, 5)
        parts = split_char_bytes(Str.to_utf8(rest), 58)
        slot_id = RocText.text_of(List.get(parts, 0) ?? [])
        preset_nm = RocText.text_of(List.get(parts, 1) ?? [])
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
                idx = RocText.digits_u64_or(idx_str, 19, 0)
                apply_page(model, idx)
            }
            "next_page" => apply_page(model, model.active_page + 1)
            "reset" => { ..init(0), last_msg: "OK reset" }
            "clear" => { ..init(0), last_msg: "OK reset" }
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
                    challenge_active: model.challenge_active,
                    challenge_set: model.challenge_set,
                    challenge_round: model.challenge_round,
                    challenge_score: model.challenge_score,
                    challenge_banked: model.challenge_banked,
                    challenge_tries: model.challenge_tries,
                    challenge_streak: model.challenge_streak,
                    challenge_hint_used: model.challenge_hint_used,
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
                    challenge_active: model.challenge_active,
                    challenge_set: model.challenge_set,
                    challenge_round: model.challenge_round,
                    challenge_score: model.challenge_score,
                    challenge_banked: model.challenge_banked,
                    challenge_tries: model.challenge_tries,
                    challenge_streak: model.challenge_streak,
                    challenge_hint_used: model.challenge_hint_used,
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
                    challenge_active: model.challenge_active,
                    challenge_set: model.challenge_set,
                    challenge_round: model.challenge_round,
                    challenge_score: model.challenge_score,
                    challenge_banked: model.challenge_banked,
                    challenge_tries: model.challenge_tries,
                    challenge_streak: model.challenge_streak,
                    challenge_hint_used: model.challenge_hint_used,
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
                    challenge_active: model.challenge_active,
                    challenge_set: model.challenge_set,
                    challenge_round: model.challenge_round,
                    challenge_score: model.challenge_score,
                    challenge_banked: model.challenge_banked,
                    challenge_tries: model.challenge_tries,
                    challenge_streak: model.challenge_streak,
                    challenge_hint_used: model.challenge_hint_used,
                }
            }
            "challenge" => start_challenge(model)
            "answer" => handle_answer(model, cmd.args)
            "hint" => handle_hint(model)
            "next" => handle_next(model)
            "help" => challenge_help_reply(model)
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
                    challenge_active: model.challenge_active,
                    challenge_set: model.challenge_set,
                    challenge_round: model.challenge_round,
                    challenge_score: model.challenge_score,
                    challenge_banked: model.challenge_banked,
                    challenge_tries: model.challenge_tries,
                    challenge_streak: model.challenge_streak,
                    challenge_hint_used: model.challenge_hint_used,
                }
            }
            _ => {
                if model.challenge_active and (parse_u64(clean)).ok {
                    handle_answer(model, [clean])
                } else {
                {
                    preset_name: model.preset_name,
                    tree_json: model.tree_json,
                    breakpoint: model.breakpoint,
                    active_page: model.active_page,
                    focused_slot: model.focused_slot,
                    sessions: model.sessions,
                    steps: model.steps + 1,
                    last_msg: "OK ev=${clean}",
                    challenge_active: model.challenge_active,
                    challenge_set: model.challenge_set,
                    challenge_round: model.challenge_round,
                    challenge_score: model.challenge_score,
                    challenge_banked: model.challenge_banked,
                    challenge_tries: model.challenge_tries,
                    challenge_streak: model.challenge_streak,
                    challenge_hint_used: model.challenge_hint_used,
                }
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
                challenge_active: model.challenge_active,
                challenge_set: model.challenge_set,
                challenge_round: model.challenge_round,
                challenge_score: model.challenge_score,
                challenge_banked: model.challenge_banked,
                challenge_tries: model.challenge_tries,
                challenge_streak: model.challenge_streak,
                challenge_hint_used: model.challenge_hint_used,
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
                challenge_active: model.challenge_active,
                challenge_set: model.challenge_set,
                challenge_round: model.challenge_round,
                challenge_score: model.challenge_score,
                challenge_banked: model.challenge_banked,
                challenge_tries: model.challenge_tries,
                challenge_streak: model.challenge_streak,
                challenge_hint_used: model.challenge_hint_used,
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
            challenge_active: model.challenge_active,
            challenge_set: model.challenge_set,
            challenge_round: model.challenge_round,
            challenge_score: model.challenge_score,
            challenge_banked: model.challenge_banked,
            challenge_tries: model.challenge_tries,
            challenge_streak: model.challenge_streak,
            challenge_hint_used: model.challenge_hint_used,
        }
    } else {
        existing_sid = find_session_id(model.sessions, slot_id)
        sid = if existing_sid == "" { "sess_${slot_id}_${app_id}" } else { existing_sid }
        updated_tree = match RocJson.decode(model.tree_json) {
            Ok(jval) => {
                rewritten = RocJson.encode_or(json_rewrite_leaf_app(jval, slot_id, app_id, sid, 0), "{}")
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
            challenge_active: model.challenge_active,
            challenge_set: model.challenge_set,
            challenge_round: model.challenge_round,
            challenge_score: model.challenge_score,
            challenge_banked: model.challenge_banked,
            challenge_tries: model.challenge_tries,
            challenge_streak: model.challenge_streak,
            challenge_hint_used: model.challenge_hint_used,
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
                challenge_active: model.challenge_active,
                challenge_set: model.challenge_set,
                challenge_round: model.challenge_round,
                challenge_score: model.challenge_score,
                challenge_banked: model.challenge_banked,
                challenge_tries: model.challenge_tries,
                challenge_streak: model.challenge_streak,
                challenge_hint_used: model.challenge_hint_used,
            }
        }
        Ok(sub_node) => {
            sub_json_str = Layout.encode(sub_node)
            match (RocJson.decode(model.tree_json), RocJson.decode(sub_json_str)) {
                (Ok(root_j), Ok(sub_j)) => {
                    prefixed_j = json_prefix_slots(sub_j, slot_id, 0)
                    replaced_str = RocJson.encode_or(json_replace_leaf(root_j, slot_id, prefixed_j, 0), "{}")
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
                                challenge_active: model.challenge_active,
                                challenge_set: model.challenge_set,
                                challenge_round: model.challenge_round,
                                challenge_score: model.challenge_score,
                                challenge_banked: model.challenge_banked,
                                challenge_tries: model.challenge_tries,
                                challenge_streak: model.challenge_streak,
                                challenge_hint_used: model.challenge_hint_used,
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
        challenge_active: model.challenge_active,
        challenge_set: model.challenge_set,
        challenge_round: model.challenge_round,
        challenge_score: model.challenge_score,
        challenge_banked: model.challenge_banked,
        challenge_tries: model.challenge_tries,
        challenge_streak: model.challenge_streak,
        challenge_hint_used: model.challenge_hint_used,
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
        challenge_active: model.challenge_active,
        challenge_set: model.challenge_set,
        challenge_round: model.challenge_round,
        challenge_score: model.challenge_score,
        challenge_banked: model.challenge_banked,
        challenge_tries: model.challenge_tries,
        challenge_streak: model.challenge_streak,
        challenge_hint_used: model.challenge_hint_used,
    }
}

# --- Arcade challenge mode -------------------------------------------------
#
# 5 escalating rounds per set. Each round describes a built-in layout in the
# prompt (preset slot counts, the preset list, SM page splitting, nesting);
# the answer is computed from the Layout presets in code below, never stored
# as a bare literal. Scoring is 100/60/30 by try plus a streak bonus of 10
# per consecutive correct round already in the streak; hint costs 25 (once
# per round). Reaching the 300-point goal by the end of round 5 wins.
# Challenge state is presenter state only: it changes no preset, tree,
# breakpoint, page, or session. Replies carry the button row, the HUD, any
# DANGER warning, and the current round's prompt in last_msg, so the stdio
# reply and the view both show them.

button_row : Str
button_row = "[Challenge] [Hint] [Next] [Help]"

challenge_goal : I64
challenge_goal = 300

challenge_help : Str
challenge_help = "Arcade: challenge starts 5 rounds, answer <n> (or a bare number) guesses a count (3 tries per round), hint costs 25 points, next banks a finished set and starts a harder one. Reach 300 points to win."

hud_line : Model -> Str
hud_line = |model| "Goal: ${I64.to_str(challenge_goal)} | Score: ${I64.to_str(model.challenge_score)} | Banked: ${I64.to_str(model.challenge_banked)} | Round: ${U64.to_str(model.challenge_round)}/5 | Tries: ${U64.to_str(model.challenge_tries)} | Streak: ${U64.to_str(model.challenge_streak)}"

preset_slot_count : Str -> U64
preset_slot_count = |name| match Layout.preset(name) {
    Ok(node) => List.len(Layout.collect_slots(node))
    Err(_) => 0
}

home_slot_count : U64
home_slot_count = List.len(Layout.collect_slots(Layout.preset_id_default_home))

home_page_count : Str -> U64
home_page_count = |bp| List.len(Layout.split_for_breakpoint(Layout.preset_id_default_home, parse_bp(bp)))

challenge_question : U64, U64 -> { prompt : Str, answer : U64, step : Str }
challenge_question = |set, round| {
    if set == 1 and round == 1 {
        { prompt: "Layout preset quarters is a 2-by-2 grid. How many embed slots does it have?", answer: preset_slot_count("quarters"), step: "multiply the grid rows by its columns" }
    } else if set == 1 and round == 2 {
        { prompt: "Preset thirds_v has three vertical columns and preset split_v has a left and a right slot. How many slots do the two presets have combined?", answer: preset_slot_count("thirds_v") + preset_slot_count("split_v"), step: "count the slots in each preset, then add them" }
    } else if set == 1 and round == 3 {
        { prompt: "The built-in presets are single, split_v, split_h, quarters, thirds_v, thirds_h, 1m3, 2m3, side_panel, multi_side_panel, tabbed, and id_default_home. How many built-in presets are there?", answer: List.len(Layout.preset_names), step: "count the preset names in the list one at a time" }
    } else if set == 1 and round == 4 {
        { prompt: "At the sm breakpoint, id_default_home puts each of explore_graph, stream, discover, apps, and qotd on its own page. Add the slots in the 2-by-2 quarters preset: what is the total?", answer: home_page_count("sm") + preset_slot_count("quarters"), step: "count the sm pages first, then add the quarters slots" }
    } else if set == 1 {
        { prompt: "Take the number of built-in presets (single, split_v, split_h, quarters, thirds_v, thirds_h, 1m3, 2m3, side_panel, multi_side_panel, tabbed, id_default_home) and add the id_default_home slots (explore_graph, stream, discover, apps, qotd). What is the total?", answer: List.len(Layout.preset_names) + home_slot_count, step: "count the presets and the home slots separately, then add them" }
    } else if set == 2 and round == 1 {
        { prompt: "Preset single has one slot, split_h has a top and a bottom slot, and quarters is a 2-by-2 grid. How many slots do the three presets have combined?", answer: preset_slot_count("single") + preset_slot_count("split_h") + preset_slot_count("quarters"), step: "count each preset's slots, then add all three counts" }
    } else if set == 2 and round == 2 {
        { prompt: "Preset thirds_v has three vertical columns, thirds_h has three horizontal bands, and split_v has a left and a right slot. How many slots combined?", answer: preset_slot_count("thirds_v") + preset_slot_count("thirds_h") + preset_slot_count("split_v"), step: "add the two thirds counts first, then the split count" }
    } else if set == 2 and round == 3 {
        { prompt: "There are 12 built-in presets and thirds_v has three vertical columns. How many more presets are there than thirds_v slots?", answer: List.len(Layout.preset_names) - preset_slot_count("thirds_v"), step: "subtract the thirds_v slot count from the preset count" }
    } else if set == 2 and round == 4 {
        { prompt: "At sm, id_default_home splits explore_graph, stream, discover, apps, and qotd onto separate pages, and there are 12 built-in presets. Pages plus presets: what is the total?", answer: home_page_count("sm") + List.len(Layout.preset_names), step: "count the sm pages, then add the preset count" }
    } else if set == 2 {
        { prompt: "The id_default_home slots are explore_graph, stream, discover, apps, and qotd, and each is checked at the xl, lg, md, and sm breakpoints. How many slot checks is that in total?", answer: home_slot_count * List.len(["xl", "lg", "md", "sm"]), step: "multiply the home slot count by the breakpoint count" }
    } else if round == 1 {
        { prompt: "Quarters is a 2-by-2 grid, thirds_v and thirds_h each have three slots, and split_h has a top and a bottom slot. How many slots do all four presets have combined?", answer: preset_slot_count("quarters") + preset_slot_count("thirds_v") + preset_slot_count("thirds_h") + preset_slot_count("split_h"), step: "add the four slot counts one preset at a time" }
    } else if round == 2 {
        { prompt: "Start with the 12 built-in presets, add the slots in the 2-by-2 quarters preset, then subtract the slots in split_v (left and right). What do you get?", answer: List.len(Layout.preset_names) + preset_slot_count("quarters") - preset_slot_count("split_v"), step: "add the quarters slots to the preset count before subtracting the split slots" }
    } else if round == 3 {
        { prompt: "Nest quarters (2-by-2) into the right slot of split_h, then nest thirds_v (three columns) into one of those quarter slots. How many slots does the nested layout have now?", answer: preset_slot_count("split_h") - 1 + preset_slot_count("quarters") - 1 + preset_slot_count("thirds_v"), step: "each nest replaces one slot with the nested preset's slots, so subtract the replaced slot each time" }
    } else if round == 4 {
        { prompt: "At sm, id_default_home makes a page each for explore_graph, stream, discover, apps, and qotd. Multiply those pages by the quarters slot count, then subtract the 12 built-in presets. What do you get?", answer: home_page_count("sm") * preset_slot_count("quarters") - List.len(Layout.preset_names), step: "multiply pages by quarters slots first, then subtract the presets" }
    } else {
        { prompt: "Check every one of the 12 built-in presets at each breakpoint (xl, lg, md, sm), then subtract the id_default_home slots (explore_graph, stream, discover, apps, qotd). How many checks remain?", answer: List.len(Layout.preset_names) * List.len(["xl", "lg", "md", "sm"]) - home_slot_count, step: "multiply presets by breakpoints first, then subtract the home slots" }
    }
}

challenge_answer : U64, U64 -> U64
challenge_answer = |set, round| (challenge_question(set, round)).answer

challenge_hint_text : Model -> Str
challenge_hint_text = |model| {
    question = challenge_question(model.challenge_set, model.challenge_round)
    margin = question.answer / 3 + 2
    low = if question.answer > margin { question.answer - margin } else { 0 }
    high = question.answer + margin
    "the answer is between ${U64.to_str(low)} and ${U64.to_str(high)}; first step: ${question.step}."
}

try_points : U64 -> I64
try_points = |tries| match tries {
    3 => 100
    2 => 60
    _ => 30
}

streak_bonus : U64 -> I64
streak_bonus = |streak| match streak {
    0 => 0
    1 => 10
    2 => 20
    3 => 30
    _ => 40
}

challenge_grade : I64 -> Str
challenge_grade = |score| if score >= 500 { "S" } else if score >= 400 { "A" } else if score >= 300 { "B" } else if score >= 200 { "C" } else { "D" }

finish_banner : I64 -> Str
finish_banner = |score| if score >= challenge_goal { "WIN! You reached the ${I64.to_str(challenge_goal)}-point goal!" } else { "LOSE - round 5 finished below the ${I64.to_str(challenge_goal)}-point goal." }

## Reply carrying the message, button row, HUD, any DANGER warning, and the
## current round's prompt in last_msg (the stdio reply line).
challenge_reply : Model, Str -> Model
challenge_reply = |model, message| {
    question = challenge_question(model.challenge_set, model.challenge_round)
    prompt = if model.challenge_active { " Round ${U64.to_str(model.challenge_round)}/5: ${question.prompt}" } else { "" }
    danger_try = if model.challenge_active and model.challenge_tries == 1 { " DANGER: last try!" } else { "" }
    danger_final = if model.challenge_active and model.challenge_round == 5 and model.challenge_score < challenge_goal { " DANGER: final round - you need ${I64.to_str(challenge_goal - model.challenge_score)} more points to win!" } else { "" }
    { ..model, steps: model.steps + 1, last_msg: "${message} ${button_row} ${hud_line(model)}${danger_try}${danger_final}${prompt}" }
}

challenge_help_reply : Model -> Model
challenge_help_reply = |model| challenge_reply(model, "COMMANDS: preset <name> | assign <slot> <app> | nest <slot> <preset> | breakpoint <xl|lg|md|sm> | page <idx> | next_page | prev_page | focus <slot> | sessions | presets | challenge | answer <n> | hint | next | help | quit ${challenge_help}")

start_challenge : Model -> Model
start_challenge = |model|
    challenge_reply(
        { ..model, challenge_active: Bool.True, challenge_set: 1, challenge_round: 1, challenge_score: 0, challenge_banked: 0, challenge_tries: 3, challenge_streak: 0, challenge_hint_used: Bool.False },
        "Challenge started! Reach ${I64.to_str(challenge_goal)} points in 5 rounds. Round 1/5 is below; answer with answer <n>. ${challenge_help}",
    )

correct_answer : Model -> Model
correct_answer = |model| {
    points = try_points(model.challenge_tries) + streak_bonus(model.challenge_streak)
    score = model.challenge_score + points
    streak = model.challenge_streak + 1
    if model.challenge_round < 5 {
        challenge_reply(
            { ..model, challenge_score: score, challenge_streak: streak, challenge_round: model.challenge_round + 1, challenge_tries: 3, challenge_hint_used: Bool.False },
            "Correct! +${I64.to_str(points)} points (score ${I64.to_str(score)}). Round ${U64.to_str(model.challenge_round + 1)}/5 is below.",
        )
    } else {
        challenge_reply(
            { ..model, challenge_active: Bool.False, challenge_score: score, challenge_streak: streak },
            "Correct! +${I64.to_str(points)} points. ${finish_banner(score)} Final score ${I64.to_str(score)}, Grade: ${challenge_grade(score)}. Type next to bank it and start a harder set.",
        )
    }
}

wrong_answer : Model -> Model
wrong_answer = |model| {
    tries = model.challenge_tries - 1
    answer = challenge_answer(model.challenge_set, model.challenge_round)
    if tries > 0 {
        message = if tries == 1 { "Wrong. DANGER: last try! One try left in round ${U64.to_str(model.challenge_round)}/5." } else { "Wrong. ${U64.to_str(tries)} tries left in round ${U64.to_str(model.challenge_round)}/5." }
        challenge_reply({ ..model, challenge_tries: tries }, message)
    } else if model.challenge_round < 5 {
        challenge_reply(
            { ..model, challenge_round: model.challenge_round + 1, challenge_tries: 3, challenge_streak: 0, challenge_hint_used: Bool.False },
            "Wrong. Out of tries - the answer was ${U64.to_str(answer)}. Round ${U64.to_str(model.challenge_round + 1)}/5 is below.",
        )
    } else {
        challenge_reply(
            { ..model, challenge_active: Bool.False, challenge_tries: 0, challenge_streak: 0 },
            "Wrong. Out of tries - the answer was ${U64.to_str(answer)}. ${finish_banner(model.challenge_score)} Final score ${I64.to_str(model.challenge_score)}, Grade: ${challenge_grade(model.challenge_score)}. Type next to bank it and start a harder set.",
        )
    }
}

list_arg : List(Str), U64 -> Str
list_arg = |args, idx| match List.get(args, idx) {
    Ok(value) => value
    Err(_) => ""
}

handle_answer : Model, List(Str) -> Model
handle_answer = |model, args| {
    parsed = parse_u64(list_arg(args, 0))
    if !model.challenge_active {
        challenge_reply(model, "No challenge round is active. Type challenge to start.")
    } else if List.len(args) != 1 or !parsed.ok {
        challenge_reply(model, "Answer with a whole number, like answer 7. No try used.")
    } else if parsed.value == challenge_answer(model.challenge_set, model.challenge_round) {
        correct_answer(model)
    } else {
        wrong_answer(model)
    }
}

handle_hint : Model -> Model
handle_hint = |model| {
    if !model.challenge_active {
        challenge_reply(model, "No hint available - no challenge round is active. Type challenge to start.")
    } else if model.challenge_hint_used {
        challenge_reply(model, "Hint already used this round: ${challenge_hint_text(model)}")
    } else {
        score = model.challenge_score - 25
        challenge_reply(
            { ..model, challenge_score: score, challenge_hint_used: Bool.True },
            "Hint (-25 points, score ${I64.to_str(score)}): ${challenge_hint_text(model)}",
        )
    }
}

handle_next : Model -> Model
handle_next = |model| {
    if model.challenge_active {
        challenge_reply(model, "Finish this set first - round ${U64.to_str(model.challenge_round)}/5 is still in play.")
    } else if model.challenge_set == 0 {
        challenge_reply(model, "No finished challenge to bank. Type challenge to start.")
    } else {
        banked = model.challenge_banked + model.challenge_score
        set = model.challenge_set + 1
        challenge_reply(
            { ..model, challenge_active: Bool.True, challenge_set: set, challenge_round: 1, challenge_score: 0, challenge_banked: banked, challenge_tries: 3, challenge_streak: 0, challenge_hint_used: Bool.False },
            "Banked ${I64.to_str(model.challenge_score)} points (banked total ${I64.to_str(banked)}). Harder set ${U64.to_str(set)}: round 1/5, goal ${I64.to_str(challenge_goal)}.",
        )
    }
}

challenge_lines : Model -> List(Str)
challenge_lines = |model| {
    if model.challenge_set == 0 {
        []
    } else if model.challenge_active {
        question = challenge_question(model.challenge_set, model.challenge_round)
        base = [
            "Challenge set ${U64.to_str(model.challenge_set)} - round ${U64.to_str(model.challenge_round)}/5 - goal ${I64.to_str(challenge_goal)}",
            question.prompt,
            "Score: ${I64.to_str(model.challenge_score)} | Banked: ${I64.to_str(model.challenge_banked)} | Tries left: ${U64.to_str(model.challenge_tries)} | Streak: ${U64.to_str(model.challenge_streak)}",
        ]
        with_danger = if model.challenge_tries == 1 { List.append(base, "DANGER: last try!") } else { base }
        with_final = if model.challenge_round == 5 and model.challenge_score < challenge_goal { List.append(with_danger, "DANGER: final round - you need ${I64.to_str(challenge_goal - model.challenge_score)} more points to win!") } else { with_danger }
        if model.challenge_hint_used { List.append(with_final, "Hint: ${challenge_hint_text(model)}") } else { with_final }
    } else {
        [
            finish_banner(model.challenge_score),
            "Final score: ${I64.to_str(model.challenge_score)} | Banked: ${I64.to_str(model.challenge_banked)} | Grade: ${challenge_grade(model.challenge_score)}",
            "Type next to bank ${I64.to_str(model.challenge_score)} points and start a harder set, or challenge to restart.",
        ]
    }
}

digit_u64 : U8 -> U64
digit_u64 = |b| match b {
    48 => 0
    49 => 1
    50 => 2
    51 => 3
    52 => 4
    53 => 5
    54 => 6
    55 => 7
    56 => 8
    _ => 9
}

digit_i64 : U8 -> I64
digit_i64 = |b| match b {
    48 => 0
    49 => 1
    50 => 2
    51 => 3
    52 => 4
    53 => 5
    54 => 6
    55 => 7
    56 => 8
    _ => 9
}

parse_u64 : Str -> { value : U64, ok : Bool }
parse_u64 = |text| {
    bytes = Str.to_utf8(text)
    parsed = List.fold(bytes, { value: 0, ok: Bool.True }, |acc, b| if b >= 48 and b <= 57 { if acc.value > 999999999 { acc } else { { value: acc.value * 10 + digit_u64(b), ok: acc.ok } } } else { { value: acc.value, ok: Bool.False } })
    { value: parsed.value, ok: parsed.ok and !List.is_empty(bytes) }
}

parse_i64_digits : List(U8) -> { value : I64, ok : Bool }
parse_i64_digits = |bytes| {
    parsed = List.fold(bytes, { value: 0, ok: Bool.True }, |acc, b| if b >= 48 and b <= 57 { if acc.value > 999999999 { acc } else { { value: acc.value * 10 + digit_i64(b), ok: acc.ok } } } else { { value: acc.value, ok: Bool.False } })
    { value: parsed.value, ok: parsed.ok and !List.is_empty(bytes) }
}

parse_i64 : Str -> { value : I64, ok : Bool }
parse_i64 = |text| {
    if Str.starts_with(text, "-") {
        parsed = parse_i64_digits(List.drop_first(Str.to_utf8(text), 1))
        { value: 0 - parsed.value, ok: parsed.ok }
    } else {
        parse_i64_digits(Str.to_utf8(text))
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
                Ui.section("Arcade Challenge", List.concat([Ui.text(button_row), Ui.text(hud_line(model))], List.map(challenge_lines(model), Ui.text))),
                Ui.note(model.last_msg),
            ]),
        ]),
        [
            Ui.action("preset_home", "preset:id_default_home", "Home"),
            Ui.action("preset_quarters", "preset:quarters", "Quarters"),
            Ui.action("preset_single", "preset:single", "Single"),
            Ui.action("next_page", "next_page", "Next Page"),
            Ui.action("challenge", "challenge", "Challenge"),
            Ui.action("hint", "hint", "Hint"),
            Ui.action("next", "next", "Next"),
            Ui.action("help", "help", "Help"),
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
        button_row,
        hud_line(model),
    ]
    Line.format_lines(List.concat(List.concat(header, challenge_lines(model)), slot_lines))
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
    RocJson.encode_or(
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
    "{}")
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
    base_fields = [
        { key: "v", value: RocJson.Number("1") },
        { key: "preset_name", value: RocJson.String(model.preset_name) },
        { key: "tree_json", value: RocJson.String(model.tree_json) },
        { key: "breakpoint", value: RocJson.String(model.breakpoint) },
        { key: "active_page", value: RocJson.Number(U64.to_str(model.active_page)) },
        { key: "focused_slot", value: RocJson.String(model.focused_slot) },
        { key: "sessions", value: RocJson.Array(sessions_json) },
        { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
        { key: "last_msg", value: RocJson.String(model.last_msg) },
    ]
    fields = if model.challenge_set == 0 {
        base_fields
    } else {
        List.concat(base_fields, [
            { key: "challenge_active", value: RocJson.Number(if model.challenge_active { "1" } else { "0" }) },
            { key: "challenge_set", value: RocJson.Number(U64.to_str(model.challenge_set)) },
            { key: "challenge_round", value: RocJson.Number(U64.to_str(model.challenge_round)) },
            { key: "challenge_score", value: RocJson.String(I64.to_str(model.challenge_score)) },
            { key: "challenge_banked", value: RocJson.String(I64.to_str(model.challenge_banked)) },
            { key: "challenge_tries", value: RocJson.Number(U64.to_str(model.challenge_tries)) },
            { key: "challenge_streak", value: RocJson.Number(U64.to_str(model.challenge_streak)) },
            { key: "challenge_hint_used", value: RocJson.Number(if model.challenge_hint_used { "1" } else { "0" }) },
        ])
    }
    RocJson.encode_or(RocJson.Object(fields), "{}")
}

restore : Str -> Model
restore = |raw| {
    match RocJson.decode(raw) {
        Err(_) => init(0)
        Ok(obj) => {
            preset_name = RocJson.get_string_or(obj, "preset_name", "")
            tree_json = RocJson.get_string_or(obj, "tree_json", "")
            if preset_name == "" or tree_json == "" {
                init(0)
            } else {
                match Layout.decode(tree_json) {
                    Err(_) => init(0)
                    Ok(_) => {
                        breakpoint = normalize_bp(RocJson.get_string_or(obj, "breakpoint", "xl"))
                        active_page = RocJson.get_digits_u64_or(obj, "active_page", 19, 0)
                        focused_slot = RocJson.get_string_or(obj, "focused_slot", "main")
                        steps = RocJson.get_digits_u64_or(obj, "steps", 19, 0)
                        last_msg = RocJson.get_string_or(obj, "last_msg", "RESTORED")
                        sessions = decode_sessions(obj)
                        challenge = restored_challenge(obj)
                        {
                            preset_name: preset_name,
                            tree_json: tree_json,
                            breakpoint: breakpoint,
                            active_page: active_page,
                            focused_slot: focused_slot,
                            sessions: sessions,
                            steps: steps,
                            last_msg: last_msg,
                            challenge_active: challenge.active,
                            challenge_set: challenge.set,
                            challenge_round: challenge.round,
                            challenge_score: challenge.score,
                            challenge_banked: challenge.banked,
                            challenge_tries: challenge.tries,
                            challenge_streak: challenge.streak,
                            challenge_hint_used: challenge.hint_used,
                        }
                    }
                }
            }
        }
    }
}

## Challenge state from a snapshot's challenge keys. Legacy snapshots have
## no such keys and restore to the inactive defaults; invalid challenge
## values also fall back to defaults rather than rejecting the layout.
restored_challenge : RocJson -> { active : Bool, set : U64, round : U64, score : I64, banked : I64, tries : U64, streak : U64, hint_used : Bool }
restored_challenge = |obj| {
    set = RocJson.get_digits_u64_or(obj, "challenge_set", 19, 0)
    round = RocJson.get_digits_u64_or(obj, "challenge_round", 19, 0)
    score = parse_i64(RocJson.get_string_or(obj, "challenge_score", ""))
    banked = parse_i64(RocJson.get_string_or(obj, "challenge_banked", ""))
    tries = RocJson.get_digits_u64_or(obj, "challenge_tries", 19, 3)
    streak = RocJson.get_digits_u64_or(obj, "challenge_streak", 19, 0)
    active = RocJson.get_digits_u64_or(obj, "challenge_active", 19, 0) == 1
    hint_used = RocJson.get_digits_u64_or(obj, "challenge_hint_used", 19, 0) == 1
    valid = set >= 1 and round >= 1 and round <= 5 and tries <= 3 and streak <= 5 and score.ok and banked.ok and (!active or tries >= 1)
    if valid {
        { active, set, round, score: score.value, banked: banked.value, tries, streak, hint_used }
    } else {
        { active: Bool.False, set: 0, round: 0, score: 0, banked: 0, tries: 3, streak: 0, hint_used: Bool.False }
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
                kind = RocJson.get_string_or(jval, "kind", "")
                slot = RocJson.get_string_or(jval, "slot_id", "")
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
                kind = RocJson.get_string_or(jval, "kind", "")
                slot = RocJson.get_string_or(jval, "slot_id", "")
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
                kind = RocJson.get_string_or(jval, "kind", "")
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
            slot_id: RocJson.get_string_or(it, "slot_id", "main"),
            app_id: RocJson.get_string_or(it, "app_id", "empty"),
            session_id: RocJson.get_string_or(it, "session_id", "sess_main"),
            title: RocJson.get_string_or(it, "title", "Main"),
            status: RocJson.get_string_or(it, "status", "foreground"),
        })
        Err(_) => []
    }
    Err(_) => []
}

# --- Wasm32-safe helpers ---

drop_prefix_bytes : Str, U64 -> Str
drop_prefix_bytes = |s, n| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    if n >= len { "" } else { RocText.text_of(List.sublist(bytes, { start: n, len: len - n })) }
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

parse_u32_or : Str, U32 -> U32
parse_u32_or = |s, fallback| RocText.digits_u64_or(s, 19, fallback.to_u64()).to_u32_wrap()

lowercase_ascii : Str -> Str
lowercase_ascii = |s| {
    bytes = Str.to_utf8(s)
    RocText.text_of(List.map(bytes, |b| if b >= 65 and b <= 90 { b + 32 } else { b }))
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

## Challenge oracle: button row and goal/score/round/tries/streak HUD are in
## the view and stdio, and every set's answers worked out by hand from the
## layout in its prompt (set 1: quarters 4, thirds_v+split_v 3+2, 12
## presets, 5 sm pages+quarters 4, 12 presets+5 home slots; set 2:
## single+split_h+quarters 1+2+4, thirds_v+thirds_h+split_v 3+3+2, 12-3,
## 5 pages+12 presets, 5 home slots*4 breakpoints; set 3: 4+3+3+2,
## 12+4-2, nested 2-1+4-1+3, 5 pages*4-12, 12 presets*4 breakpoints-5).
expect {
    Str.contains(view(init(0)), "[Challenge] [Hint] [Next] [Help]")
    and Str.contains(view(init(0)), "Goal: 300")
    and Str.contains(view(init(0)), "Score: 0")
    and Str.contains(view(init(0)), "Round: 0/5")
    and Str.contains(view(init(0)), "Tries: 3")
    and Str.contains(view(init(0)), "Streak: 0")
    and Str.contains(stdio_view(init(0)), "[Challenge] [Hint] [Next] [Help]")
    and Str.contains(stdio_view(init(0)), "Goal: 300")
    and Str.contains(stdio_view(update(init(0), 1, "help")), "[Challenge] [Hint] [Next] [Help]")
    and List.map([1, 2, 3, 4, 5], |r| challenge_answer(1, r)) == [4, 5, 12, 9, 17]
    and List.map([1, 2, 3, 4, 5], |r| challenge_answer(2, r)) == [7, 8, 9, 17, 20]
    and List.map([1, 2, 3, 4, 5], |r| challenge_answer(3, r)) == [12, 14, 7, 8, 43]
}

## Challenge oracle: set 1 played to a win, all first-try (one as a bare
## number), so scoring is 100+110+120+130+140 with the streak bonus = 600,
## WIN, grade S in the stdio reply; the layout is untouched, and next banks
## the 600 and starts the harder set 2 (whose first answer is 7).
expect {
    c1 = update(init(0), 1, "challenge")
    c2 = update(c1, 1, "4")
    c3 = update(c2, 1, "answer 5")
    c4 = update(c3, 1, "answer 12")
    c5 = update(c4, 1, "answer 9")
    c6 = update(c5, 1, "answer 17")
    n1 = update(c6, 1, "next")
    n2 = update(n1, 1, "answer 7")
    c1.challenge_active and c1.challenge_round == 1
    and Str.contains(stdio_view(c1), "[Challenge] [Hint] [Next] [Help]")
    and Str.contains(stdio_view(c1), "How many embed slots does it have?")
    and c2.challenge_score == 100 and c3.challenge_score == 210
    and c4.challenge_score == 330 and c5.challenge_score == 460
    and c6.challenge_score == 600 and !c6.challenge_active
    and Str.contains(stdio_view(c6), "WIN")
    and Str.contains(stdio_view(c6), "Grade: S")
    and List.any(challenge_lines(c6), |l| Str.contains(l, "WIN"))
    and c6.preset_name == "id_default_home" and List.len(c6.sessions) == 5
    and n1.challenge_active and n1.challenge_set == 2 and n1.challenge_round == 1
    and n1.challenge_score == 0 and n1.challenge_banked == 600
    and n2.challenge_score == 100 and n2.challenge_round == 2
}

## Challenge oracle: second-try scores 60, third-try scores 30 plus the
## streak bonus, the last try raises DANGER in the stdio reply and the
## challenge lines, and hint costs 25 once per round (even from zero),
## gives a range and a first step rather than the answer, and uses no try.
expect {
    s1 = update(init(0), 1, "challenge")
    s2 = update(s1, 1, "hint")
    c1 = update(init(0), 1, "challenge")
    w1 = update(c1, 1, "answer 999")
    a1 = update(w1, 1, "answer 4")
    h1 = update(a1, 1, "hint")
    h2 = update(h1, 1, "hint")
    w2 = update(h2, 1, "answer 999")
    w3 = update(w2, 1, "answer 999")
    a2 = update(w3, 1, "answer 5")
    s2.challenge_score == -25 and s2.challenge_hint_used
    and w1.challenge_tries == 2 and a1.challenge_score == 60 and a1.challenge_streak == 1
    and h1.challenge_score == 35 and h1.challenge_tries == 3
    and Str.contains(h1.last_msg, "between 2 and 8")
    and h2.challenge_score == 35
    and w3.challenge_tries == 1
    and Str.contains(stdio_view(w3), "DANGER")
    and List.any(challenge_lines(w3), |l| Str.contains(l, "DANGER"))
    and a2.challenge_score == 75 and a2.challenge_round == 3
}

## Challenge oracle: losing every round (3 wrong answers each) ends below
## the goal after round 5 with the LOSE banner and grade D in the stdio
## reply; next during a set is refused, and next after the loss still
## banks and starts set 2.
expect {
    c1 = update(init(0), 1, "challenge")
    early = update(c1, 1, "next")
    w = List.fold(["answer 999", "answer 999", "answer 999", "answer 999", "answer 999", "answer 999", "answer 999", "answer 999", "answer 999", "answer 999", "answer 999", "answer 999", "answer 999", "answer 999", "answer 999"], c1, |m, line| update(m, 1, line))
    n1 = update(w, 1, "next")
    early.challenge_active and early.challenge_round == 1
    and !w.challenge_active and w.challenge_round == 5 and w.challenge_score == 0
    and Str.contains(stdio_view(w), "LOSE")
    and Str.contains(stdio_view(w), "Grade: D")
    and List.any(challenge_lines(w), |l| Str.contains(l, "LOSE"))
    and n1.challenge_active and n1.challenge_set == 2 and n1.challenge_banked == 0
}

## Challenge oracle: a mid-challenge snapshot carries the challenge keys
## and round-trips exactly alongside the layout; with no challenge started
## the snapshot is the legacy form with no challenge keys, and restoring
## it leaves the challenge inactive.
expect {
    m0 = update(init(0), 1, "preset:quarters")
    m1 = update(m0, 1, "challenge")
    m2 = update(m1, 1, "answer 4")
    m3 = update(m2, 1, "hint")
    m4 = update(m3, 1, "answer 999")
    Str.contains(snapshot(m4), "\"challenge_set\"")
    and restore(snapshot(m4)) == m4
    and snapshot(restore(snapshot(m4))) == snapshot(m4)
    and !Str.contains(snapshot(m0), "challenge")
    and !Str.contains(snapshot(init(0)), "challenge")
    and restore(snapshot(m0)).challenge_set == 0
    and !restore(snapshot(m0)).challenge_active
    and restore(snapshot(m0)) == m0
    and update(init(0), 1, "4").challenge_set == 0
    and Str.contains(update(init(0), 1, "answer 4").last_msg, "No challenge round is active")
}

# --- Shared Primitives integration ------------------------------------------

canonical_item_uri : Str -> Str
canonical_item_uri = |id| Primitives.canonical_uri("layout", "preset", id)

expect {
    u = canonical_item_uri("home")
    u == "id.layout/v1:preset:home"
        and Primitives.normalize_slug_or("layout item", "fallback") == "layout-item"
        and update(init(0), 1, "reset").last_msg == "OK reset"
        and update(init(0), 1, "clear").last_msg == "OK reset"
}
