import graph.Graph
import lib.Line
import lib.RocJson
import lib.Ui
import lib.RocText
import kit.Commands

## Core Graph (Rummager Collections + Cobweb Transclusion + Multi-Parent Graph Objects).
##
## Features:
## - Multi-parent graph objects addressed by canonical `id://<id>` URIs with
##   explicit `public` / `private` object policy.
## - Rummager collections grouping object IDs while filtering private members
##   out of non-owner views with zero hidden-count metadata leak (D2).
## - Cobweb transclusion slots supporting both `live` (tracks source edits) and
##   `snapshot` (pinned to snapshot text) modes, rendering `"unavailable"` for
##   private targets without leaking title, body, or existence details.
## - Semantic JSON v1 (`Ui.render_json`) and escape-free `roc-stdio` line CLI.

GraphObj : {
    id : Str,
    title : Str,
    body : Str,
    owner : Str,
    policy : Str,
    parents : List(Str),
}

Collection : {
    id : Str,
    title : Str,
    members : List(Str),
}

Transclusion : {
    link_id : Str,
    source_id : Str,
    target_id : Str,
    kind : Str,
    pinned_body : Str,
}

Model : {
    objects : List(GraphObj),
    collections : List(Collection),
    transclusions : List(Transclusion),
    events : U64,
    last_participant : U64,
    last_payload : Str,
    outcome : Str,
    stdio_reply : Str,
}

App := {}.{
    State : Model

    ## Explicit export for hosts. Rendering and updating never submit a plan.
    graph_plan : Model -> Str
    graph_plan = |model| public_parent_plan(model.objects)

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
    objects: [],
    collections: [],
    transclusions: [],
    events: 0,
    last_participant: 0,
    last_payload: "",
    outcome: "init",
    stdio_reply: "READY core-graph objects=0 collections=0",
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

# --- WASM / World update ---------------------------------------------------

update : Model, U64, Str -> Model
update = |model, pid, ev| Commands.route_event(model, pid, ev, { json: apply_json_cmd, line: apply_line_cmd })

apply_json_cmd : Model, RocJson -> Model
apply_json_cmd = |model, doc| {
    kind = str_field(doc, "kind")
    if kind == "object" or kind == "UpsertObject" {
        m1 = upsert_object(
            model,
            str_field(doc, "id"),
            str_field(doc, "title"),
            str_field(doc, "body"),
            str_field(doc, "owner"),
            str_field(doc, "policy"),
            List.map(RocJson.get_array_or(doc, "parents", []), as_str_or_empty),
        )
        { ..m1, stdio_reply: "" }
    } else if kind == "add_parent" {
        m1 = add_parent(model, str_field(doc, "id"), str_field(doc, "parent_id"))
        { ..m1, stdio_reply: "" }
    } else if kind == "collection" {
        m1 = upsert_collection(model, str_field(doc, "id"), str_field(doc, "title"), List.map(RocJson.get_array_or(doc, "members", []), as_str_or_empty))
        { ..m1, stdio_reply: "" }
    } else if kind == "add_member" {
        m1 = add_collection_member(model, str_field(doc, "collection_id"), str_field(doc, "member_id"))
        { ..m1, stdio_reply: "" }
    } else if kind == "transclude" {
        m1 = add_transclusion(
            model,
            str_field(doc, "link_id"),
            str_field(doc, "source_id"),
            str_field(doc, "target_id"),
            str_field(doc, "mode"),
            str_field(doc, "pinned_body"),
        )
        { ..m1, stdio_reply: "" }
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
        "object" => {
            rest = tail_after_first_space(cmd.raw)
            sp = RocText.split_first_word(rest)
            if sp.first == "" {
                { ..model, stdio_reply: "ERR: usage object <id> <body>" }
            } else {
                m1 = upsert_object(model, sp.first, sp.first, sp.rest, "alice", "public", [])
                { ..m1, stdio_reply: "OBJECT_SAVED uri=id://${sp.first}" }
            }
        }
        "parent" => {
            cid = Line.arg(cmd, 0) ?? ""
            pid_str = Line.arg(cmd, 1) ?? ""
            m1 = add_parent(model, cid, pid_str)
            { ..m1, stdio_reply: "PARENT_LINKED child=${cid} parent=${pid_str} outcome=${m1.outcome}" }
        }
        "collect" => {
            col_id = Line.arg(cmd, 0) ?? ""
            mem_id = Line.arg(cmd, 1) ?? ""
            if col_id == "" or mem_id == "" {
                { ..model, stdio_reply: "ERR: usage collect <collection_id> <object_id>" }
            } else {
                m1 = add_collection_member(model, col_id, mem_id)
                { ..m1, stdio_reply: "COLLECTED col=${col_id} member=${mem_id}" }
            }
        }
        "transclude" => {
            mode = Line.arg(cmd, 0) ?? "live"
            tgt = Line.arg(cmd, 1) ?? ""
            if tgt == "" {
                { ..model, stdio_reply: "ERR: usage transclude <live|snapshot> <target_id>" }
            } else {
                pinned = match find_obj(model.objects, tgt) {
                    Ok(o) => o.body
                    Err(_) => ""
                }
                lid = "lnk-${U64.to_str(List.len(model.transclusions) + 1)}"
                m1 = add_transclusion(model, lid, "root", tgt, mode, pinned)
                { ..m1, stdio_reply: "TRANSCLUDED id=${lid} mode=${mode} target=id://${tgt}" }
            }
        }
        "graph-plan" => { ..model, outcome: "graph-plan", stdio_reply: App.graph_plan(model) }
        "list" => {
            {
                ..model,
                stdio_reply: "GRAPH objects=${U64.to_str(List.len(model.objects))} collections=${U64.to_str(List.len(model.collections))} transclusions=${U64.to_str(List.len(model.transclusions))}",
            }
        }
        "reset" => init(0)
        "clear" => init(0)
        "help" => { ..model, stdio_reply: help_text }
        "usage" => { ..model, stdio_reply: help_text }
        _ => { ..model, stdio_reply: "ERR: unknown_command" }
    }
}

help_text : Str
help_text = "COMMANDS: object <id> <body> | parent <child> <parent> | collect <col> <obj> | transclude <live|snapshot> <target> | graph-plan | list | reset | clear | help | usage | quit"

# --- Domain operations -----------------------------------------------------

upsert_object : Model, Str, Str, Str, Str, Str, List(Str) -> Model
upsert_object = |model, raw_id, title, body, owner, policy, parents| {
    oid = if raw_id == "" { "obj-${U64.to_str(List.len(model.objects) + 1)}" } else { raw_id }
    pol = if policy == "private" { "private" } else { "public" }
    own = if owner == "" { "alice" } else { owner }
    t = if title == "" { oid } else { title }
    entry = { id: oid, title: t, body: body, owner: own, policy: pol, parents: parents }
    next = if List.any(model.objects, |o| o.id == oid) {
        List.map(model.objects, |o| {
            if o.id == oid {
                merged_parents = if List.is_empty(parents) { o.parents } else { parents }
                { ..entry, parents: merged_parents }
            } else {
                o
            }
        })
    } else {
        List.append(model.objects, entry)
    }
    { ..model, objects: next, outcome: "object-saved" }
}

add_parent : Model, Str, Str -> Model
add_parent = |model, child_id, parent_id| {
    if child_id == "" or parent_id == "" or child_id == parent_id or !List.any(model.objects, |o| o.id == child_id) {
        { ..model, outcome: "refused" }
    } else {
        next = List.map(model.objects, |o| {
            if o.id == child_id and !List.any(o.parents, |p| p == parent_id) {
                { ..o, parents: List.append(o.parents, parent_id) }
            } else {
                o
            }
        })
        { ..model, objects: next, outcome: "parent-added" }
    }
}

upsert_collection : Model, Str, Str, List(Str) -> Model
upsert_collection = |model, raw_id, title, members| {
    cid = if raw_id == "" { "col-${U64.to_str(List.len(model.collections) + 1)}" } else { raw_id }
    t = if title == "" { cid } else { title }
    entry = { id: cid, title: t, members: members }
    next = if List.any(model.collections, |c| c.id == cid) {
        List.map(model.collections, |c| if c.id == cid { entry } else { c })
    } else {
        List.append(model.collections, entry)
    }
    { ..model, collections: next, outcome: "collection-saved" }
}

add_collection_member : Model, Str, Str -> Model
add_collection_member = |model, col_id, mem_id| {
    if List.any(model.collections, |c| c.id == col_id) {
        next = List.map(model.collections, |c| {
            if c.id == col_id and !List.any(c.members, |m| m == mem_id) {
                { ..c, members: List.append(c.members, mem_id) }
            } else {
                c
            }
        })
        { ..model, collections: next, outcome: "member-added" }
    } else {
        { ..model, collections: List.append(model.collections, { id: col_id, title: col_id, members: [mem_id] }), outcome: "member-added" }
    }
}

add_transclusion : Model, Str, Str, Str, Str, Str -> Model
add_transclusion = |model, raw_lid, source_id, target_id, mode, pinned_body| {
    lid = if raw_lid == "" { "lnk-${U64.to_str(List.len(model.transclusions) + 1)}" } else { raw_lid }
    norm_kind = if mode == "snapshot" { "snapshot" } else { "live" }
    pin = if norm_kind == "snapshot" and pinned_body == "" {
        match find_obj(model.objects, target_id) {
            Ok(o) => o.body
            Err(_) => ""
        }
    } else {
        pinned_body
    }
    tr = { link_id: lid, source_id: source_id, target_id: target_id, kind: norm_kind, pinned_body: pin }
    { ..model, transclusions: List.append(model.transclusions, tr), outcome: "transcluded" }
}

## Resolve a transclusion slot for a non-owner viewer: private targets yield
## `"unavailable"` with zero body/title leak; live embeds track target updates;
## snapshot embeds stay pinned.
resolve_slot : List(GraphObj), Transclusion -> { status : Str, body : Str }
resolve_slot = |objects, tr| {
    match find_obj(objects, tr.target_id) {
        Err(_) => { status: "unavailable", body: "" }
        Ok(obj) =>
            if obj.policy == "private" {
                { status: "unavailable", body: "" }
            } else if tr.kind == "snapshot" {
                { status: "shown", body: tr.pinned_body }
            } else {
                { status: "shown", body: obj.body }
            }
    }
}

find_obj : List(GraphObj), Str -> Try(GraphObj, [NotFound])
find_obj = |objs, id| match List.find_first(objs, |o| o.id == id) {
    Ok(found) => Ok(found)
    Err(_) => Err(NotFound)
}

## A local nickname cannot stand in for a portable descriptor. Propose
## only parent links between public objects with full descriptor IDs. Do
## not export object bodies, raw event payloads, counts or owner data.
public_parent_plan : List(GraphObj) -> Str
public_parent_plan = |objects| {
    visible = List.keep_if(objects, |o| o.policy == "public" and Graph.is_descriptor_id(o.id))
    operations : List(Graph.Operation)
    operations = List.fold(visible, [], |acc, child| {
        List.fold(child.parents, acc, |links, parent| {
            if List.len(links) <= 1024 and List.any(visible, |o| o.id == parent) {
                List.append(links, Link(child.id, "parent", parent, "", Bool.False))
            } else {
                links
            }
        })
    })
    match Graph.plan(operations) {
        Ok(json) => json
        Err(_) => "ERR: graph_plan_too_large"
    }
}

# --- Semantic UI view ------------------------------------------------------

view : Model -> Str
view = |model| {
    pub_objs = List.keep_if(model.objects, |o| o.policy != "private")
    obj_items = if List.is_empty(pub_objs) {
        [Ui.item_text("(no public graph objects)")]
    } else {
        List.map(pub_objs, |o| Ui.item_text("id://${o.id} (${o.title}) parents=${U64.to_str(List.len(o.parents))}"))
    }
    col_items = if List.is_empty(model.collections) {
        [Ui.item_text("(no rummager collections)")]
    } else {
        List.map(model.collections, |c| {
            pub_mems = List.keep_if(c.members, |mid| match find_obj(model.objects, mid) {
                Ok(o) => o.policy != "private"
                Err(_) => Bool.False
            })
            Ui.item_text("${c.id}: ${c.title} (${U64.to_str(List.len(pub_mems))} visible)")
        })
    }
    tr_items = if List.is_empty(model.transclusions) {
        [Ui.item_text("(no transclusions)")]
    } else {
        List.map(model.transclusions, |tr| {
            res = resolve_slot(model.objects, tr)
            if res.status == "unavailable" {
                Ui.item_text("${tr.link_id} [${tr.kind}]: unavailable")
            } else {
                Ui.item_text("${tr.link_id} [${tr.kind}] id://${tr.target_id}: ${res.body}")
            }
        })
    }
    status_summary = "objects=${U64.to_str(List.len(pub_objs))} collections=${U64.to_str(List.len(model.collections))} transclusions=${U64.to_str(List.len(model.transclusions))}"
    reply_nodes = if model.stdio_reply == "" or Str.starts_with(model.stdio_reply, "READY ") {
        []
    } else if Str.starts_with(model.stdio_reply, "GRAPH ") {
        [Ui.text("GRAPH ${status_summary}")]
    } else {
        [Ui.text(model.stdio_reply)]
    }
    doc = Ui.doc(
        "Core Graph",
        Ui.document([
            Ui.page(
                "Core Graph (Rummager + Cobweb)",
                List.concat(
                    [
                        Ui.section("Graph Objects", [Ui.list("unordered", obj_items)]),
                        Ui.section("Rummager Collections", [Ui.list("unordered", col_items)]),
                        Ui.section("Cobweb Transclusions", [Ui.list("unordered", tr_items)]),
                    ],
                    List.append(reply_nodes, Ui.status_bar_text("core-graph", status_summary)),
                ),
            ),
        ]),
        [
            Ui.action("new_obj", "object", "New Object"),
            Ui.action("transclude", "transclude", "Transclude"),
            Ui.action("reset", "reset", "Reset"),
            Ui.action("help", "help", "Help"),
        ],
    )
    Ui.render_json(doc)
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

# --- Records, Wants, Snapshot / Restore ------------------------------------

wants : Model -> Str
wants = |_model| "{\"v\":1,\"subscribe\":[\"graph\"],\"requests\":[]}"

records : Model -> Str
records = |model| {
    pub_objs = List.keep_if(model.objects, |o| o.policy != "private")
    o_j = Str.join_with(List.map(pub_objs, encode_obj), ",")
    c_j = Str.join_with(List.map(model.collections, |c| encode_col_public(model.objects, c)), ",")
    t_j = Str.join_with(List.map(model.transclusions, |tr| encode_tr_resolved(model.objects, tr)), ",")
    "{\"app_id\":\"core-graph\",\"events\":${U64.to_str(model.events)},\"last_participant\":${U64.to_str(model.last_participant)},\"last_payload\":${Line.json_quote(model.last_payload)},\"outcome\":${Line.json_quote(model.outcome)},\"objects\":[${o_j}],\"collections\":[${c_j}],\"transclusions\":[${t_j}]}"
}

encode_obj : GraphObj -> Str
encode_obj = |o| {
    pars = Str.join_with(List.map(o.parents, Line.json_quote), ",")
    "{\"id\":${Line.json_quote(o.id)},\"uri\":${Line.json_quote("id://${o.id}")},\"title\":${Line.json_quote(o.title)},\"body\":${Line.json_quote(o.body)},\"owner\":${Line.json_quote(o.owner)},\"policy\":${Line.json_quote(o.policy)},\"parents\":[${pars}]}"
}

encode_col_public : List(GraphObj), Collection -> Str
encode_col_public = |objs, c| {
    vis_mems = List.keep_if(c.members, |mid| match find_obj(objs, mid) {
        Ok(o) => o.policy != "private"
        Err(_) => Bool.False
    })
    m_j = Str.join_with(List.map(vis_mems, Line.json_quote), ",")
    "{\"id\":${Line.json_quote(c.id)},\"title\":${Line.json_quote(c.title)},\"members\":[${m_j}]}"
}

encode_col_raw : Collection -> Str
encode_col_raw = |c| {
    m_j = Str.join_with(List.map(c.members, Line.json_quote), ",")
    "{\"id\":${Line.json_quote(c.id)},\"title\":${Line.json_quote(c.title)},\"members\":[${m_j}]}"
}

encode_tr_resolved : List(GraphObj), Transclusion -> Str
encode_tr_resolved = |objs, tr| {
    res = resolve_slot(objs, tr)
    if res.status == "unavailable" {
        "{\"link_id\":${Line.json_quote(tr.link_id)},\"kind\":${Line.json_quote(tr.kind)},\"status\":\"unavailable\"}"
    } else {
        "{\"link_id\":${Line.json_quote(tr.link_id)},\"target_id\":${Line.json_quote(tr.target_id)},\"kind\":${Line.json_quote(tr.kind)},\"status\":\"shown\",\"body\":${Line.json_quote(res.body)}}"
    }
}

encode_tr_raw : Transclusion -> Str
encode_tr_raw = |tr| {
    "{\"link_id\":${Line.json_quote(tr.link_id)},\"source_id\":${Line.json_quote(tr.source_id)},\"target_id\":${Line.json_quote(tr.target_id)},\"kind\":${Line.json_quote(tr.kind)},\"pinned_body\":${Line.json_quote(tr.pinned_body)}}"
}

snapshot : Model -> Str
snapshot = |model| {
    o_j = Str.join_with(List.map(model.objects, encode_obj), ",")
    c_j = Str.join_with(List.map(model.collections, encode_col_raw), ",")
    t_j = Str.join_with(List.map(model.transclusions, encode_tr_raw), ",")
    "{\"v\":\"CG1\",\"events\":${U64.to_str(model.events)},\"lp\":${U64.to_str(model.last_participant)},\"pl\":${Line.json_quote(model.last_payload)},\"outcome\":${Line.json_quote(model.outcome)},\"objects\":[${o_j}],\"collections\":[${c_j}],\"transclusions\":[${t_j}]}"
}

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) =>
        if str_field(doc, "v") != "CG1" {
            init(0)
        } else {
            objs = List.map(RocJson.get_array_or(doc, "objects", []), |i| {
                id: str_field(i, "id"),
                title: str_field(i, "title"),
                body: str_field(i, "body"),
                owner: str_field(i, "owner"),
                policy: str_field(i, "policy"),
                parents: List.map(RocJson.get_array_or(i, "parents", []), as_str_or_empty),
            })
            cols = List.map(RocJson.get_array_or(doc, "collections", []), |i| {
                id: str_field(i, "id"),
                title: str_field(i, "title"),
                members: List.map(RocJson.get_array_or(i, "members", []), as_str_or_empty),
            })
            trs = List.map(RocJson.get_array_or(doc, "transclusions", []), |i| {
                link_id: str_field(i, "link_id"),
                source_id: str_field(i, "source_id"),
                target_id: str_field(i, "target_id"),
                kind: str_field(i, "kind"),
                pinned_body: str_field(i, "pinned_body"),
            })
            {
                objects: objs,
                collections: cols,
                transclusions: trs,
                events: RocJson.get_number_u64_or(doc, "events", 0),
                last_participant: RocJson.get_number_u64_or(doc, "lp", 0),
                last_payload: str_field(doc, "pl"),
                outcome: str_field(doc, "outcome"),
                stdio_reply: "READY core-graph",
            }
        }
}

# --- Shared helpers --------------------------------------------------------

str_field : RocJson, Str -> Str
str_field = |val, key| RocJson.get_string_or(val, key, "")

as_str_or_empty : RocJson -> Str
as_str_or_empty = |val| match RocJson.as_string(val) {
    Ok(s) => s
    Err(_) => ""
}

tail_after_first_space : Str -> Str
tail_after_first_space = |s| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    i0 = skip_spaces(bytes, 0, len)
    i1 = skip_non_spaces(bytes, i0, len)
    i2 = skip_spaces(bytes, i1, len)
    if i2 >= len { "" } else { RocText.text_of(List.sublist(bytes, { start: i2, len: len - i2 })) }
}

skip_spaces : List(U8), U64, U64 -> U64
skip_spaces = |bytes, idx, len|
    if idx >= len { len } else if byte_at(bytes, idx) == 32 { skip_spaces(bytes, idx + 1, len) } else { idx }

skip_non_spaces : List(U8), U64, U64 -> U64
skip_non_spaces = |bytes, idx, len|
    if idx >= len { len } else if byte_at(bytes, idx) != 32 { skip_non_spaces(bytes, idx + 1, len) } else { idx }

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| List.get(bytes, idx) ?? 0

# --- Expect tests ----------------------------------------------------------

expect {
    # Live vs Snapshot transclusion tracking
    m0 = upsert_object(init(1), "doc-1", "Source", "Version 1", "alice", "public", [])
    m1 = add_transclusion(m0, "lnk-live", "post", "doc-1", "live", "")
    m2 = add_transclusion(m1, "lnk-snap", "post", "doc-1", "snapshot", "Version 1")
    m3 = upsert_object(m2, "doc-1", "Source", "Version 2 UPDATED", "alice", "public", [])
    live_res = match List.get(m3.transclusions, 0) {
        Ok(tr) => resolve_slot(m3.objects, tr)
        Err(_) => { status: "", body: "" }
    }
    snap_res = match List.get(m3.transclusions, 1) {
        Ok(tr) => resolve_slot(m3.objects, tr)
        Err(_) => { status: "", body: "" }
    }
    live_res.body == "Version 2 UPDATED" and snap_res.body == "Version 1"
}

expect {
    # D2 zero metadata leak on private transclusion & mixed collection
    m0 = upsert_object(init(1), "pub-1", "Public", "hello", "alice", "public", [])
    m1 = upsert_object(m0, "priv-1", "TOP-SECRET-OMEGA", "CLASSIFIED", "bob", "private", [])
    m2 = upsert_collection(m1, "col-1", "Mixed", ["pub-1", "priv-1"])
    m3 = add_transclusion(m2, "lnk-p", "post", "priv-1", "snapshot", "CLASSIFIED")
    rec_raw = records(m3)
    !Str.contains(rec_raw, "TOP-SECRET-OMEGA") and !Str.contains(rec_raw, "CLASSIFIED") and Str.contains(rec_raw, "\"unavailable\"")
}

expect {
    # Multi-parent graph object + snapshot round-trip
    m0 = upsert_object(init(1), "child", "Child", "body", "alice", "public", ["p1"])
    m1 = add_parent(m0, "child", "p2")
    restored = restore(snapshot(m1))
    p_cnt = match find_obj(restored.objects, "child") {
        Ok(o) => List.len(o.parents)
        Err(_) => 0
    }
    p_cnt == 2 and restore("bad").events == 0
}

# Export oracle: missing, private and local endpoints contribute no
# operations. A public parent becomes a directed link without its body.
expect {
    child = "content/raw-blake3-256.aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
    parent = "content/raw-blake3-256.bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
    secret = "content/raw-blake3-256.cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc"
    missing = "content/raw-blake3-256.dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd"
    m0 = upsert_object(init(1), child, "Child", "body", "alice", "public", [parent, secret, missing, "local"])
    m1 = upsert_object(m0, secret, "Secret", "body", "bob", "private", [child])
    m2 = upsert_object(m1, "local", "Local", "body", "alice", "public", [child])
    m3 = upsert_object(m2, parent, "Parent", "body", "bob", "public", [])
    proposed = stdio_view(stdio_update(m3, "graph-plan"))
    App.graph_plan(m2) == "{\"operations\":[]}" and
        proposed == "{\"operations\":[{\"op\":\"link\",\"from\":\"content/raw-blake3-256.aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\",\"relation\":\"parent\",\"to\":\"content/raw-blake3-256.bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\",\"note\":\"\",\"undirected\":false}]}" and
        proposed == App.graph_plan(restore(snapshot(m3)))
}

# Interactive help/usage enumerate real commands, reset/clear return init(0), invalid command reports error.
expect {
    m1 = stdio_update(stdio_update(init(0), "object n1 hello"), "collect c1 n1")
    helped = stdio_update(m1, "help")
    used = stdio_update(m1, "usage")
    bad = stdio_update(m1, "bogus")
    Str.starts_with(stdio_view(helped), "COMMANDS:")
    and Str.contains(stdio_view(helped), "object <id> <body>")
    and Str.contains(stdio_view(helped), "reset")
    and Str.contains(stdio_view(helped), "clear")
    and stdio_view(used) == stdio_view(helped)
    and List.len(helped.objects) == 1
    and stdio_update(m1, "reset") == init(0)
    and stdio_update(m1, "clear") == init(0)
    and Str.starts_with(stdio_view(bad), "ERR:")
    and Str.contains(view(init(0)), "\"help\"")
    and Str.contains(view(init(0)), "\"reset\"")
}

# Oracle: Semantic UI Help button renders help_text in view(model), reset clears it back to init(0),
# valid JSON mutations clear stale help text, and list reply in view(model) never leaks private object counts (D2).
expect {
    m1 = update(init(0), 1, "object n1 hello")
    helped = update(m1, 1, "help")
    reset_after_help = update(helped, 1, "reset")
    after_json = update(helped, 1, "{\"kind\":\"object\",\"id\":\"n2\",\"title\":\"N2\",\"body\":\"hi\",\"owner\":\"alice\",\"policy\":\"public\"}")
    priv = upsert_object(init(1), "priv-1", "TOP-SECRET-OMEGA", "CLASSIFIED", "bob", "private", [])
    listed_priv = update(priv, 1, "list")
    Str.contains(view(helped), "COMMANDS:")
    and view(helped) != view(m1)
    and List.len(helped.objects) == 1
    and reset_after_help == init(0)
    and view(reset_after_help) == view(init(0))
    and !Str.contains(view(reset_after_help), "COMMANDS:")
    and !Str.contains(view(after_json), "COMMANDS:")
    and List.len(after_json.objects) == 2
    and Str.contains(view(listed_priv), "GRAPH objects=0 ")
    and !Str.contains(view(listed_priv), "objects=1")
}
