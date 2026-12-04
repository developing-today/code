import lib.Ui
import lib.Line
import lib.RocJson

## Recommendations — Provenance-tracked recommendation envelopes and merged
## sidebar feed with strict read-authority filtering, opt-out control, and
## search-history privacy isolation.
##
## Features:
## - Merged sidebar feed containing `recent`, `recommendations` (`reco_edges`
##   provenance envelopes), and `activity`.
## - Strictly monotonic versioned provenance envelopes (`family: "recommendation"`,
##   `class: "recommendation"`, RFC 3339 `captured_at`, monotonic `version`,
##   `inputs_ref`, `source_kind` in `"cooccur"|"similar_user"`, and
##   `payload: { reason, score }`).
## - Strict read-authority filter: private `obj-private-secret` is readable
##   ONLY by `["alice"]`. Viewer `alice` sees it in both `envelopes` and
##   `sidebar.recommendations`; `bob` / `outsider` NEVER see it anywhere.
## - Opt-out (`opt_out on|off`): excludes all `similar_user` recommendations
##   while retaining public `cooccur` recommendations.
## - Search-history privacy isolation: `retention_policies["search-history"].query_text_enabled`
##   defaults strictly to `false`; `search <query>` records anonymized event
##   count ONLY without storing raw query text.

Envelope : {
    object_id : Str,
    captured_at : Str,
    version : U64,
    inputs_ref : Str,
    source_kind : Str,
    readable_by : List(Str),
    reason : Str,
    score : Str,
}

FeedItem : {
    object_id : Str,
    title : Str,
    timestamp : Str,
    readable_by : List(Str),
}

Model : {
    viewer : Str,
    opt_out : Bool,
    envelopes : List(Envelope),
    next_version : U64,
    query_text_enabled : Bool,
    search_event_count : U64,
    steps : U64,
    last_msg : Str,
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

seed_envelopes : List(Envelope)
seed_envelopes = [
    {
        object_id: "obj-systems-guide",
        captured_at: "2026-11-30T12:00:00Z",
        version: 1,
        inputs_ref: "graph:cooccur:edge-1",
        source_kind: "cooccur",
        readable_by: [],
        reason: "Co-referenced with core graph architecture",
        score: "0.94",
    },
    {
        object_id: "obj-roc-patterns",
        captured_at: "2026-11-30T12:01:00Z",
        version: 2,
        inputs_ref: "graph:similar-user:cohort-k7",
        source_kind: "similar_user",
        readable_by: [],
        reason: "Frequently read by k>=5 similar readers",
        score: "0.88",
    },
    {
        object_id: "obj-private-secret",
        captured_at: "2026-11-30T12:02:00Z",
        version: 3,
        inputs_ref: "acl:alice-vault:edge-3",
        source_kind: "cooccur",
        readable_by: ["alice"],
        reason: "Linked from alice private vault notes",
        score: "0.97",
    },
    {
        object_id: "obj-protocol-spec",
        captured_at: "2026-11-30T12:03:00Z",
        version: 4,
        inputs_ref: "graph:cooccur:edge-4",
        source_kind: "cooccur",
        readable_by: [],
        reason: "Co-visited with transport protocol RFCs",
        score: "0.85",
    },
]

seed_recent : List(FeedItem)
seed_recent = [
    {
        object_id: "obj-systems-guide",
        title: "Systems Architecture Guide",
        timestamp: "2026-11-30T11:45:00Z",
        readable_by: [],
    },
    {
        object_id: "obj-protocol-spec",
        title: "Multi-Platform Protocol Spec",
        timestamp: "2026-11-30T11:50:00Z",
        readable_by: [],
    },
    {
        object_id: "obj-private-secret",
        title: "Alice Private Design Notes",
        timestamp: "2026-11-30T11:55:00Z",
        readable_by: ["alice"],
    },
]

seed_activity : List(FeedItem)
seed_activity = [
    {
        object_id: "obj-roc-patterns",
        title: "Updated deterministic Roc patterns",
        timestamp: "2026-11-30T11:58:00Z",
        readable_by: [],
    },
    {
        object_id: "obj-systems-guide",
        title: "Added provenance envelope schema",
        timestamp: "2026-11-30T11:59:00Z",
        readable_by: [],
    },
]

init : U64 -> Model
init = |_seed| {
    viewer: "bob",
    opt_out: Bool.False,
    envelopes: seed_envelopes,
    next_version: 5,
    query_text_enabled: Bool.False,
    search_event_count: 0,
    steps: 0,
    last_msg: "READY recommendations viewer=bob opt_out=false query_text_enabled=false",
}

wants : Model -> Str
wants = |_model| "{}"

# --- Command Dispatch ------------------------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    cmd = Line.parse_line(raw_ev)
    match cmd.command {
        "" => model
        "viewer" => handle_viewer(model, cmd)
        "opt_out" => handle_opt_out(model, cmd)
        "search" => handle_search(model, cmd)
        "add_rec" => handle_add_rec(model, cmd)
        "feed" => handle_feed(model)
        "policy" => handle_policy(model)
        "help" => {
            ..model,
            steps: model.steps + 1,
            last_msg: "COMMANDS: viewer <name> | opt_out <on|off> | search <query> | add_rec <object_id> <reason> | feed | policy | quit",
        }
        "quit" => {
            ..model,
            steps: model.steps + 1,
            last_msg: "BYE recommendations",
        }
        _ => {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: unknown_command ${cmd.command}",
        }
    }
}

handle_viewer : Model, Line.Command -> Model
handle_viewer = |model, cmd| {
    name = match Line.arg(cmd, 0) {
        Ok(n) => lowercase_ascii(Line.format_line(n))
        Err(_) => ""
    }
    if name == "" {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: missing_viewer",
        }
    } else {
        next_m = { ..model, viewer: name, steps: model.steps + 1, last_msg: "" }
        vis = visible_envelopes(next_m)
        {
            ..next_m,
            last_msg: "VIEWER=${name} visible=${U64.to_str(List.len(vis))} opt_out=${bool_str(next_m.opt_out)}",
        }
    }
}

handle_opt_out : Model, Line.Command -> Model
handle_opt_out = |model, cmd| {
    raw = match Line.arg(cmd, 0) {
        Ok(v) => lowercase_ascii(Line.format_line(v))
        Err(_) => ""
    }
    if raw == "on" or raw == "true" or raw == "1" {
        next_m = { ..model, opt_out: Bool.True, steps: model.steps + 1, last_msg: "" }
        vis = visible_envelopes(next_m)
        {
            ..next_m,
            last_msg: "OPT_OUT=on visible=${U64.to_str(List.len(vis))}",
        }
    } else if raw == "off" or raw == "false" or raw == "0" {
        next_m = { ..model, opt_out: Bool.False, steps: model.steps + 1, last_msg: "" }
        vis = visible_envelopes(next_m)
        {
            ..next_m,
            last_msg: "OPT_OUT=off visible=${U64.to_str(List.len(vis))}",
        }
    } else {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: invalid_opt_out_value",
        }
    }
}

handle_search : Model, Line.Command -> Model
handle_search = |model, cmd| {
    query = Line.format_line(tail_after_first_space(cmd.raw))
    if query == "" {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: empty_search_query",
        }
    } else {
        # Privacy isolation: NEVER retain raw query text when query_text_enabled is false.
        next_count = model.search_event_count + 1
        {
            ..model,
            search_event_count: next_count,
            steps: model.steps + 1,
            last_msg: "SEARCH_RECORDED anonymized_event_count=${U64.to_str(next_count)} query_text_enabled=${bool_str(model.query_text_enabled)}",
        }
    }
}

handle_add_rec : Model, Line.Command -> Model
handle_add_rec = |model, cmd| {
    rest = tail_after_first_space(cmd.raw)
    split = split_first_word(rest)
    obj_id = Line.format_line(split.first)
    reason = Line.format_line(split.rest)
    if obj_id == "" or reason == "" {
        {
            ..model,
            steps: model.steps + 1,
            last_msg: "ERROR: missing_add_rec_args",
        }
    } else {
        src_kind = match Line.param(cmd, "source") {
            Ok(s) =>
                if lowercase_ascii(s) == "similar_user" {
                    "similar_user"
                } else {
                    "cooccur"
                }
            Err(_) => "cooccur"
        }
        v = model.next_version
        env = {
            object_id: obj_id,
            captured_at: "2026-11-30T12:10:00Z",
            version: v,
            inputs_ref: "graph:${src_kind}:edge-${U64.to_str(v)}",
            source_kind: src_kind,
            readable_by: [],
            reason: reason,
            score: "0.82",
        }
        next_envs = append_env_capped(model.envelopes, env, 32)
        {
            ..model,
            envelopes: next_envs,
            next_version: v + 1,
            steps: model.steps + 1,
            last_msg: "ADDED_REC object_id=${obj_id} version=${U64.to_str(v)} source=${src_kind}",
        }
    }
}

handle_feed : Model -> Model
handle_feed = |model| {
    vis_recs = visible_envelopes(model)
    vis_recent = visible_feed_items(seed_recent, model.viewer)
    vis_act = visible_feed_items(seed_activity, model.viewer)
    rec_ids = Str.join_with(List.map(vis_recs, |e| e.object_id), ",")
    {
        ..model,
        steps: model.steps + 1,
        last_msg: "FEED viewer=${model.viewer} opt_out=${bool_str(model.opt_out)} recent=${U64.to_str(List.len(vis_recent))} recommendations=${U64.to_str(List.len(vis_recs))} activity=${U64.to_str(List.len(vis_act))} ids=[${rec_ids}]",
    }
}

handle_policy : Model -> Model
handle_policy = |model| {
    {
        ..model,
        steps: model.steps + 1,
        last_msg: "POLICY search-history.query_text_enabled=${bool_str(model.query_text_enabled)} anonymized_event_count=${U64.to_str(model.search_event_count)}",
    }
}

# --- Read-Authority & Opt-Out Filtering ------------------------------------

can_read_acl : List(Str), Str -> Bool
can_read_acl = |acl, viewer| {
    if List.is_empty(acl) {
        Bool.True
    } else {
        List.any(acl, |allowed| allowed == viewer)
    }
}

visible_envelopes : Model -> List(Envelope)
visible_envelopes = |model| {
    List.keep_if(model.envelopes, |env| {
        auth_ok = can_read_acl(env.readable_by, model.viewer)
        opt_ok = if model.opt_out { env.source_kind != "similar_user" } else { Bool.True }
        auth_ok and opt_ok
    })
}

visible_feed_items : List(FeedItem), Str -> List(FeedItem)
visible_feed_items = |items, viewer| {
    List.keep_if(items, |item| can_read_acl(item.readable_by, viewer))
}

append_env_capped : List(Envelope), Envelope, U64 -> List(Envelope)
append_env_capped = |xs, item, cap| {
    appended = List.append(xs, item)
    len = List.len(appended)
    if len > cap {
        List.sublist(appended, { start: len - cap, len: cap })
    } else {
        appended
    }
}

# --- Semantic JSON v1 View / Layout ----------------------------------------

view : Model -> Str
view = |model| layout(model, 80, 24)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    w_str = U64.to_str(if width == 0 { 80 } else { width })
    h_str = U64.to_str(if height == 0 { 24 } else { height })
    vis_recs = visible_envelopes(model)
    vis_recent = visible_feed_items(seed_recent, model.viewer)
    vis_act = visible_feed_items(seed_activity, model.viewer)

    rec_items = if List.is_empty(vis_recs) {
        [Ui.item_text("(no recommendations visible)")]
    } else {
        List.map(vis_recs, |e| {
            Ui.item_text("v${U64.to_str(e.version)} ${e.object_id} [${e.source_kind}] (${e.score}) — ${e.reason}")
        })
    }

    recent_items = List.map(vis_recent, |it| Ui.item_text("${it.object_id}: ${it.title}"))
    act_items = List.map(vis_act, |it| Ui.item_text("${it.object_id}: ${it.title}"))

    policy_banner = Ui.alert(
        "info",
        "search-history query_text_enabled=${bool_str(model.query_text_enabled)} | anonymized_events=${U64.to_str(model.search_event_count)} | opt_out=${bool_str(model.opt_out)}",
    )

    sidebar_node = Ui.sidebar("Merged Feed (${model.viewer})", [
        Ui.section("Recent", [Ui.list("unordered", recent_items)]),
        Ui.section("Recommendations (reco_edges)", [Ui.list("ordered", rec_items)]),
        Ui.section("Activity", [Ui.list("unordered", act_items)]),
    ])

    status_bar = Ui.status_bar_text(
        "recommendations",
        "viewer=${model.viewer} opt_out=${bool_str(model.opt_out)} envelopes=${U64.to_str(List.len(vis_recs))} query_text_enabled=${bool_str(model.query_text_enabled)} vp=${w_str}x${h_str}",
    )

    root = Ui.document([
        Ui.page("Recommendations", [
            Ui.heading(1, "Recommendations & Merged Sidebar Feed"),
            policy_banner,
            Ui.text(model.last_msg),
            sidebar_node,
            status_bar,
        ]),
    ])

    doc = Ui.doc("Recommendations", root, [
        Ui.action("viewer_alice", "viewer alice", "View as Alice"),
        Ui.action("viewer_bob", "viewer bob", "View as Bob"),
        Ui.action("opt_out_on", "opt_out on", "Opt-Out On"),
        Ui.action("opt_out_off", "opt_out off", "Opt-Out Off"),
        Ui.action("policy", "policy", "Inspect Retention Policy"),
    ])
    Ui.render_json(doc)
}

# --- Escape-Free Stdio View ------------------------------------------------

stdio_view : Model -> Str
stdio_view = |model| {
    vis_recs = visible_envelopes(model)
    vis_recent = visible_feed_items(seed_recent, model.viewer)
    vis_act = visible_feed_items(seed_activity, model.viewer)
    rec_summary = Str.join_with(
        List.map(vis_recs, |e| "${e.object_id}@v${U64.to_str(e.version)}(${e.source_kind})"),
        ", ",
    )
    header = "RECOMMENDATIONS viewer=${model.viewer} opt_out=${bool_str(model.opt_out)} query_text_enabled=${bool_str(model.query_text_enabled)} searches=${U64.to_str(model.search_event_count)}"
    feed_line = "SIDEBAR recent=${U64.to_str(List.len(vis_recent))} recommendations=${U64.to_str(List.len(vis_recs))} activity=${U64.to_str(List.len(vis_act))} items=[${rec_summary}]"
    Line.format_lines([header, feed_line, model.last_msg])
}

# --- Records, Snapshot, Restore --------------------------------------------

encode_envelope_json : Envelope -> RocJson
encode_envelope_json = |e| {
    RocJson.Object([
        { key: "object_id", value: RocJson.String(e.object_id) },
        { key: "family", value: RocJson.String("recommendation") },
        { key: "class", value: RocJson.String("recommendation") },
        { key: "captured_at", value: RocJson.String(e.captured_at) },
        { key: "version", value: RocJson.Number(U64.to_str(e.version)) },
        { key: "inputs_ref", value: RocJson.String(e.inputs_ref) },
        { key: "source_kind", value: RocJson.String(e.source_kind) },
        {
            key: "payload",
            value: RocJson.Object([
                { key: "reason", value: RocJson.String(e.reason) },
                { key: "score", value: RocJson.Number(e.score) },
            ]),
        },
    ])
}

encode_feed_item_json : FeedItem -> RocJson
encode_feed_item_json = |it| {
    RocJson.Object([
        { key: "object_id", value: RocJson.String(it.object_id) },
        { key: "title", value: RocJson.String(it.title) },
        { key: "timestamp", value: RocJson.String(it.timestamp) },
    ])
}

records : Model -> Str
records = |model| {
    vis_recs = visible_envelopes(model)
    vis_recent = visible_feed_items(seed_recent, model.viewer)
    vis_act = visible_feed_items(seed_activity, model.viewer)
    envs_j = List.map(vis_recs, encode_envelope_json)
    recent_j = List.map(vis_recent, encode_feed_item_json)
    act_j = List.map(vis_act, encode_feed_item_json)
    encode_json_safe(
        RocJson.Object([
            { key: "app_id", value: RocJson.String("recommendations") },
            { key: "ok", value: RocJson.Bool(Bool.True) },
            { key: "viewer", value: RocJson.String(model.viewer) },
            { key: "opt_out", value: RocJson.Bool(model.opt_out) },
            { key: "envelopes", value: RocJson.Array(envs_j) },
            {
                key: "sidebar",
                value: RocJson.Object([
                    { key: "recent", value: RocJson.Array(recent_j) },
                    { key: "recommendations", value: RocJson.Array(envs_j) },
                    { key: "activity", value: RocJson.Array(act_j) },
                ]),
            },
            {
                key: "retention_policies",
                value: RocJson.Object([
                    {
                        key: "search-history",
                        value: RocJson.Object([
                            { key: "query_text_enabled", value: RocJson.Bool(model.query_text_enabled) },
                            { key: "anonymized_event_count", value: RocJson.Number(U64.to_str(model.search_event_count)) },
                        ]),
                    },
                ]),
            },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
            { key: "last_msg", value: RocJson.String(model.last_msg) },
        ]),
    )
}

snapshot : Model -> Str
snapshot = |model| {
    envs_j = List.map(model.envelopes, |e| {
        RocJson.Object([
            { key: "object_id", value: RocJson.String(e.object_id) },
            { key: "captured_at", value: RocJson.String(e.captured_at) },
            { key: "version", value: RocJson.Number(U64.to_str(e.version)) },
            { key: "inputs_ref", value: RocJson.String(e.inputs_ref) },
            { key: "source_kind", value: RocJson.String(e.source_kind) },
            { key: "readable_by", value: RocJson.Array(List.map(e.readable_by, |u| RocJson.String(u))) },
            { key: "reason", value: RocJson.String(e.reason) },
            { key: "score", value: RocJson.String(e.score) },
        ])
    })
    encode_json_safe(
        RocJson.Object([
            { key: "v", value: RocJson.String("RECO1") },
            { key: "viewer", value: RocJson.String(model.viewer) },
            { key: "opt_out", value: RocJson.Bool(model.opt_out) },
            { key: "envelopes", value: RocJson.Array(envs_j) },
            { key: "next_version", value: RocJson.Number(U64.to_str(model.next_version)) },
            { key: "query_text_enabled", value: RocJson.Bool(model.query_text_enabled) },
            { key: "search_event_count", value: RocJson.Number(U64.to_str(model.search_event_count)) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
            { key: "last_msg", value: RocJson.String(model.last_msg) },
        ]),
    )
}

restore : Str -> Model
restore = |raw| match RocJson.decode(raw) {
    Err(_) => init(0)
    Ok(obj) =>
        if json_str_or(obj, "v", "") != "RECO1" {
            init(0)
        } else {
            viewer = json_str_or(obj, "viewer", "bob")
            restored_envs = decode_envelopes(obj)
            max_v = List.fold(restored_envs, 0, |best, e| if e.version > best { e.version } else { best })
            nv_raw = json_u64_or(obj, "next_version", max_v + 1)
            next_version = if nv_raw <= max_v { max_v + 1 } else { nv_raw }
            {
                viewer: if viewer == "" { "bob" } else { viewer },
                opt_out: json_bool_or(obj, "opt_out", Bool.False),
                envelopes: restored_envs,
                next_version: next_version,
                query_text_enabled: json_bool_or(obj, "query_text_enabled", Bool.False),
                search_event_count: json_u64_or(obj, "search_event_count", 0),
                steps: json_u64_or(obj, "steps", 0),
                last_msg: json_str_or(obj, "last_msg", "READY recommendations"),
            }
        }
}

decode_envelopes : RocJson -> List(Envelope)
decode_envelopes = |obj| match RocJson.get(obj, "envelopes") {
    Ok(v) => match RocJson.as_array(v) {
        Ok(items) => List.fold(items, [], |acc, it| {
            oid = json_str_or(it, "object_id", "")
            if oid == "" {
                acc
            } else {
                sk = json_str_or(it, "source_kind", "cooccur")
                norm_sk = if sk == "similar_user" { "similar_user" } else { "cooccur" }
                List.append(acc, {
                    object_id: oid,
                    captured_at: json_str_or(it, "captured_at", "2026-11-30T12:00:00Z"),
                    version: json_u64_or(it, "version", 1),
                    inputs_ref: json_str_or(it, "inputs_ref", "graph:cooccur:restored"),
                    source_kind: norm_sk,
                    readable_by: json_str_list_or(it, "readable_by"),
                    reason: json_str_or(it, "reason", "Restored recommendation"),
                    score: json_str_or(it, "score", "0.80"),
                })
            }
        })
        Err(_) => seed_envelopes
    }
    Err(_) => seed_envelopes
}

# --- Wasm32-Safe Helpers ---------------------------------------------------

bool_str : Bool -> Str
bool_str = |b| if b { "true" } else { "false" }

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

json_bool_or : RocJson, Str, Bool -> Bool
json_bool_or = |obj, key, fallback| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_bool(v) {
        Ok(b) => b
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

json_str_list_or : RocJson, Str -> List(Str)
json_str_list_or = |obj, key| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_array(v) {
        Ok(items) => List.fold(items, [], |acc, it| match RocJson.as_string(it) {
            Ok(s) => List.append(acc, s)
            Err(_) => acc
        })
        Err(_) => []
    }
    Err(_) => []
}

parse_u64_or : Str, U64 -> U64
parse_u64_or = |s, fallback| {
    bytes = trim_spaces_bytes(Str.to_utf8(s))
    len = List.len(bytes)
    if len == 0 {
        fallback
    } else {
        parse_digits(bytes, 0, len, 0, fallback)
    }
}

parse_digits : List(U8), U64, U64, U64, U64 -> U64
parse_digits = |bytes, idx, len, acc, fallback| {
    if idx >= len {
        acc
    } else {
        b = byte_at(bytes, idx)
        if b >= 48 and b <= 57 {
            digit = (b - 48).to_u64()
            if acc > 1000000000000000000 {
                fallback
            } else {
                parse_digits(bytes, idx + 1, len, acc * 10 + digit, fallback)
            }
        } else {
            fallback
        }
    }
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

trim_spaces_bytes : List(U8) -> List(U8)
trim_spaces_bytes = |bytes| {
    len = List.len(bytes)
    start = skip_spaces(bytes, 0, len)
    end = trim_end_idx(bytes, len)
    if start >= end { [] } else { List.sublist(bytes, { start: start, len: end - start }) }
}

trim_end_idx : List(U8), U64 -> U64
trim_end_idx = |bytes, end|
    if end == 0 { 0 } else if byte_at(bytes, end - 1) == 32 { trim_end_idx(bytes, end - 1) } else { end }

lowercase_ascii : Str -> Str
lowercase_ascii = |s| bytes_to_str(lowercase_ascii_bytes(Str.to_utf8(s)))

lowercase_ascii_bytes : List(U8) -> List(U8)
lowercase_ascii_bytes = |bytes| List.map(bytes, |b| if b >= 65 and b <= 90 { b + 32 } else { b })

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| List.get(bytes, idx) ?? 0

bytes_to_str : List(U8) -> Str
bytes_to_str = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

# --- Unit Expect Tests -----------------------------------------------------

# 1. Provenance envelopes have strictly monotonic versions and required metadata
expect {
    m0 = init(0)
    m1 = update(m0, 1, "add_rec obj-new-guide Recommended after reading protocols")
    vis = visible_envelopes(m1)
    check = List.fold(vis, { ok: Bool.True, prev: 0 }, |acc, e| {
        { ok: acc.ok and e.version > acc.prev, prev: e.version }
    })
    r = records(m1)
    check.ok
    and List.len(vis) >= 3
    and Str.contains(r, "\"family\":\"recommendation\"")
    and Str.contains(r, "\"class\":\"recommendation\"")
    and Str.contains(r, "\"captured_at\":\"2026-11-30T")
    and Str.contains(r, "\"inputs_ref\":\"graph:")
}

# 2. Read-authority isolation: alice sees obj-private-secret; bob & outsider NEVER do
expect {
    m0 = init(0)
    m_alice = update(m0, 1, "viewer alice")
    m_bob = update(m_alice, 1, "viewer bob")
    m_out = update(m_alice, 1, "viewer outsider")
    alice_rec = records(m_alice)
    bob_rec = records(m_bob)
    out_rec = records(m_out)
    alice_vis = visible_envelopes(m_alice)
    bob_vis = visible_envelopes(m_bob)
    out_vis = visible_envelopes(m_out)
    List.any(alice_vis, |e| e.object_id == "obj-private-secret")
    and Str.contains(alice_rec, "obj-private-secret")
    and !List.any(bob_vis, |e| e.object_id == "obj-private-secret")
    and !Str.contains(bob_rec, "obj-private-secret")
    and !Str.contains(view(m_bob), "obj-private-secret")
    and !Str.contains(stdio_view(m_bob), "obj-private-secret")
    and !List.any(out_vis, |e| e.object_id == "obj-private-secret")
    and !Str.contains(out_rec, "obj-private-secret")
}

# 3. Opt-out excludes all similar_user recommendations while keeping public cooccur
expect {
    m0 = init(0)
    m_on = update(m0, 1, "opt_out on")
    m_off = update(m_on, 1, "opt_out off")
    vis_on = visible_envelopes(m_on)
    vis_off = visible_envelopes(m_off)
    List.any(vis_off, |e| e.source_kind == "similar_user")
    and !List.any(vis_on, |e| e.source_kind == "similar_user")
    and List.any(vis_on, |e| e.source_kind == "cooccur")
}

# 4. Search-history privacy isolation: query_text_enabled == false, raw query not retained
expect {
    m0 = init(0)
    m1 = update(m0, 1, "search ultra-secret-medical-query")
    m2 = update(m1, 1, "policy")
    r = records(m2)
    s = snapshot(m2)
    !m2.query_text_enabled
    and m2.search_event_count == 1
    and Str.contains(r, "\"query_text_enabled\":false")
    and Str.contains(r, "\"anonymized_event_count\":1")
    and !Str.contains(r, "ultra-secret-medical-query")
    and !Str.contains(s, "ultra-secret-medical-query")
    and !Str.contains(stdio_view(m1), "ultra-secret-medical-query")
}

# 5. Merged sidebar contains recent, recommendations, activity + Semantic JSON v1 + empty wants
expect {
    m0 = init(0)
    m1 = update(m0, 1, "feed")
    r = records(m1)
    v = view(m1)
    l = layout(m1, 120, 40)
    sv = stdio_view(m1)
    Str.contains(r, "\"sidebar\":{\"recent\":[")
    and Str.contains(r, "\"recommendations\":[")
    and Str.contains(r, "\"activity\":[")
    and Str.contains(v, "\"kind\":\"semantic\"")
    and Str.contains(l, "\"kind\":\"semantic\"")
    and wants(m1) == "{}"
    and !Line.has_escape(sv)
}

# 6. Snapshot / restore round-trip identity & malformed restore totality
expect {
    m0 = init(0)
    m1 = update(m0, 1, "viewer alice")
    m2 = update(m1, 1, "opt_out on")
    m3 = update(m2, 1, "search private-term")
    m4 = update(m3, 1, "add_rec obj-extra Extra provenance edge")
    s1 = snapshot(m4)
    rt = restore(s1)
    bad = restore("<<<malformed-reco-snapshot>>>")
    snapshot(rt) == s1
    and records(rt) == records(m4)
    and view(rt) == view(m4)
    and snapshot(bad) == snapshot(init(0))
}
