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
## - A deterministic `challenge` game over graph objects, parent links and
##   collection visibility: `answer <...>` scores points and builds a streak,
##   wrong answers take strikes (three lose), reaching the goal wins, `hint`
##   costs points, `next` banks the score into a harder round, and `quit`
##   leaves the game back to the graph commands.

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
    game_status : Str,
    game_round : U64,
    game_score : U64,
    game_banked : U64,
    game_streak : U64,
    game_strikes : U64,
    game_goal : U64,
    game_step : U64,
    game_hinted : Bool,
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
    game_status: "idle",
    game_round: 0,
    game_score: 0,
    game_banked: 0,
    game_streak: 0,
    game_strikes: 0,
    game_goal: 0,
    game_step: 0,
    game_hinted: Bool.False,
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

# --- WASM / World update ---------------------------------------------------

update : Model, U64, Str -> Model
update = |model, pid, ev| Commands.route_event(model, pid, ev, { json: apply_json_cmd, line: apply_line_cmd })

apply_json_cmd : Model, RocJson -> Model
apply_json_cmd = |model, doc| {
    kind = RocJson.get_string_or(doc, "kind", "")
    if kind == "object" or kind == "UpsertObject" {
        m1 = upsert_object(
            model,
            RocJson.get_string_or(doc, "id", ""),
            RocJson.get_string_or(doc, "title", ""),
            RocJson.get_string_or(doc, "body", ""),
            RocJson.get_string_or(doc, "owner", ""),
            RocJson.get_string_or(doc, "policy", ""),
            List.map(RocJson.get_array_or(doc, "parents", []), as_str_or_empty),
        )
        { ..m1, stdio_reply: "" }
    } else if kind == "add_parent" {
        m1 = add_parent(model, RocJson.get_string_or(doc, "id", ""), RocJson.get_string_or(doc, "parent_id", ""))
        { ..m1, stdio_reply: "" }
    } else if kind == "collection" {
        m1 = upsert_collection(model, RocJson.get_string_or(doc, "id", ""), RocJson.get_string_or(doc, "title", ""), List.map(RocJson.get_array_or(doc, "members", []), as_str_or_empty))
        { ..m1, stdio_reply: "" }
    } else if kind == "add_member" {
        m1 = add_collection_member(model, RocJson.get_string_or(doc, "collection_id", ""), RocJson.get_string_or(doc, "member_id", ""))
        { ..m1, stdio_reply: "" }
    } else if kind == "transclude" {
        m1 = add_transclusion(
            model,
            RocJson.get_string_or(doc, "link_id", ""),
            RocJson.get_string_or(doc, "source_id", ""),
            RocJson.get_string_or(doc, "target_id", ""),
            RocJson.get_string_or(doc, "mode", ""),
            RocJson.get_string_or(doc, "pinned_body", ""),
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
        "quit" =>
            if model.game_status == "idle" {
                { ..model, outcome: "quit", stdio_reply: "BYE" }
            } else {
                quit_challenge(model)
            }
        "challenge" => start_challenge_cmd(model)
        "answer" => answer_challenge(model, Line.arg(cmd, 0) ?? "")
        "hint" => hint_challenge(model)
        "next" => next_challenge(model)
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
help_text = "COMMANDS: object <id> <body> | parent <child> <parent> | collect <col> <obj> | transclude <live|snapshot> <target> | graph-plan | list | challenge | answer <count|id> | hint | next | reset | clear | help | usage | quit"

# --- Challenge game --------------------------------------------------------
#
# Deterministic rounds over the app's own domain. Questions cycle through
# counting public objects, identifying a correct parent link, and counting
# collection members visible to a non-owner; the numbers, the goal and the
# points per answer all grow with the round. The puzzle graph is synthetic,
# so playing never reads or leaks the model's private objects.

challenge_goal : U64 -> U64
challenge_goal = |rnd| if rnd <= 1 { 50 } else { 50 + 30 * (rnd - 1) }

round_bonus : U64 -> U64
round_bonus = |rnd| if rnd <= 1 { 0 } else { 5 * (rnd - 1) }

game_lives : Model -> U64
game_lives = |model| if model.game_strikes >= 3 { 0 } else { 3 - model.game_strikes }

mod_three : U64 -> U64
mod_three = |n| if n < 3 { n } else { mod_three(n - 3) }

third_of : U64 -> U64
third_of = |n| if n < 3 { 0 } else { 1 + third_of(n - 3) }

question_kind : Model -> U64
question_kind = |model| mod_three(model.game_step)

public_total : Model -> U64
public_total = |model| 6 + model.game_round + model.game_step

parent_key : Model -> U64
parent_key = |model| 2 + model.game_round + model.game_step

collection_members : Model -> U64
collection_members = |model| 5 + model.game_round + model.game_step

collection_private : Model -> U64
collection_private = |model| 1 + model.game_round

expected_answer : Model -> Str
expected_answer = |model| {
    kind = question_kind(model)
    if kind == 0 {
        U64.to_str(public_total(model) - third_of(public_total(model)))
    } else if kind == 1 {
        "oak-${U64.to_str(parent_key(model))}"
    } else {
        U64.to_str(collection_members(model) - collection_private(model))
    }
}

question_text : Model -> Str
question_text = |model| {
    kind = question_kind(model)
    if kind == 0 {
        "A graph holds ${U64.to_str(public_total(model))} objects and every 3rd object is private. How many objects are public? Reply: answer <count>"
    } else if kind == 1 {
        k = U64.to_str(parent_key(model))
        "Parent links: leaf-${k} -> oak-${k}, leaf-${k} -> root-${k}, sprout-${k} -> pine-${U64.to_str(parent_key(model) + 1)}, sprout-${k} -> birch-${U64.to_str(parent_key(model) + 2)}. Besides root-${k}, which object is a parent of leaf-${k}? Reply: answer <id>"
    } else {
        "Collection basket-${U64.to_str(model.game_round)} holds ${U64.to_str(collection_members(model))} members and ${U64.to_str(collection_private(model))} of them are private. How many members are visible to a non-owner? Reply: answer <count>"
    }
}

hint_text : Model -> Str
hint_text = |model| {
    kind = question_kind(model)
    if kind == 0 {
        "Private objects stay out of public views, so exclude every 3rd object from the total instead of counting the whole graph."
    } else if kind == 1 {
        k = U64.to_str(parent_key(model))
        "Follow only the parent links that start at leaf-${k}, and set aside the root-${k} link the question already names."
    } else {
        "Collections filter private members out of non-owner views, so subtract the private members from the collection total."
    }
}

challenge_summary : Model -> Str
challenge_summary = |model|
    "round=${U64.to_str(model.game_round)} goal=${U64.to_str(model.game_goal)} score=${U64.to_str(model.game_score)} banked=${U64.to_str(model.game_banked)} lives=${U64.to_str(game_lives(model))} streak=${U64.to_str(model.game_streak)} status=${model.game_status}"

challenge_line : Model -> Str
challenge_line = |model|
    "CHALLENGE ${challenge_summary(model)} step=${U64.to_str(model.game_step + 1)} | ${question_text(model)}"

start_round : Model, U64 -> Model
start_round = |model, rnd| {
    m1 = {
        ..model,
        game_status: "playing",
        game_round: rnd,
        game_score: 0,
        game_streak: 0,
        game_strikes: 0,
        game_goal: challenge_goal(rnd),
        game_step: 0,
        game_hinted: Bool.False,
        outcome: "challenge",
    }
    { ..m1, stdio_reply: challenge_line(m1) }
}

start_challenge_cmd : Model -> Model
start_challenge_cmd = |model|
    if model.game_status == "playing" {
        { ..model, outcome: "challenge", stdio_reply: challenge_line(model) }
    } else if model.game_status == "won" or model.game_status == "lost" {
        { ..model, stdio_reply: "CHALLENGE_FINISHED ${challenge_summary(model)} | use next for a harder round (banks score) or quit to go back" }
    } else {
        start_round(model, if model.game_round == 0 { 1 } else { model.game_round })
    }

answer_challenge : Model, Str -> Model
answer_challenge = |model, given|
    if model.game_status != "playing" {
        { ..model, stdio_reply: "ERR: no challenge in progress (start with challenge)" }
    } else if given == "" {
        { ..model, stdio_reply: "ERR: usage answer <count|id>" }
    } else if given == expected_answer(model) or given == "id://${expected_answer(model)}" {
        points = 10 + round_bonus(model.game_round) + 5 * model.game_streak
        score2 = model.game_score + points
        m1 = {
            ..model,
            game_score: score2,
            game_streak: model.game_streak + 1,
            game_step: model.game_step + 1,
            game_hinted: Bool.False,
        }
        if score2 >= model.game_goal {
            m2 = { ..m1, game_status: "won", outcome: "challenge-won" }
            { ..m2, stdio_reply: "WIN ${challenge_summary(m2)} points=+${U64.to_str(points)} | use next for a harder round (banks score) or quit to go back" }
        } else {
            m2 = { ..m1, outcome: "challenge-correct" }
            { ..m2, stdio_reply: "CORRECT points=+${U64.to_str(points)} | ${challenge_line(m2)}" }
        }
    } else {
        strikes2 = model.game_strikes + 1
        m1 = {
            ..model,
            game_strikes: strikes2,
            game_streak: 0,
            game_step: model.game_step + 1,
            game_hinted: Bool.False,
        }
        if strikes2 >= 3 {
            m2 = { ..m1, game_status: "lost", outcome: "challenge-lost" }
            { ..m2, stdio_reply: "LOSE ${challenge_summary(m2)} strikes=${U64.to_str(strikes2)} | use next for a harder round (banks score) or quit to go back" }
        } else {
            m2 = { ..m1, outcome: "challenge-wrong" }
            { ..m2, stdio_reply: "WRONG strike=${U64.to_str(strikes2)} lives=${U64.to_str(game_lives(m2))} streak=0 | ${challenge_line(m2)}" }
        }
    }

hint_challenge : Model -> Model
hint_challenge = |model|
    if model.game_status != "playing" {
        { ..model, stdio_reply: "ERR: no challenge in progress (start with challenge)" }
    } else if model.game_hinted {
        { ..model, stdio_reply: "HINT already shown for this question (no extra cost) | ${hint_text(model)} | ${challenge_line(model)}" }
    } else {
        cost = if model.game_score >= 5 { 5 } else { model.game_score }
        m1 = { ..model, game_score: model.game_score - cost, game_hinted: Bool.True, outcome: "challenge-hint" }
        { ..m1, stdio_reply: "HINT cost=${U64.to_str(cost)} score=${U64.to_str(m1.game_score)} | ${hint_text(model)} | ${challenge_line(m1)}" }
    }

next_challenge : Model -> Model
next_challenge = |model|
    if model.game_status == "won" or model.game_status == "lost" {
        banked = model.game_banked + model.game_score
        m1 = start_round({ ..model, game_banked: banked }, model.game_round + 1)
        { ..m1, outcome: "challenge-next", stdio_reply: "NEXT banked=${U64.to_str(banked)} | ${challenge_line(m1)}" }
    } else {
        { ..model, stdio_reply: "ERR: next is available after winning or losing a challenge round" }
    }

quit_challenge : Model -> Model
quit_challenge = |model| {
    m1 = {
        ..model,
        game_status: "idle",
        game_score: 0,
        game_streak: 0,
        game_strikes: 0,
        game_goal: 0,
        game_step: 0,
        game_hinted: Bool.False,
        outcome: "challenge-quit",
    }
    { ..m1, stdio_reply: "CHALLENGE_QUIT back to core-graph round=${U64.to_str(m1.game_round)} banked=${U64.to_str(m1.game_banked)} (unbanked score cleared; challenge restarts the round)" }
}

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
    challenge_prompt = if model.game_status == "playing" {
        question_text(model)
    } else if model.game_status == "won" or model.game_status == "lost" {
        "Round ${model.game_status}: use next for a harder round (banks score) or quit to go back."
    } else {
        "Start a deterministic graph challenge with challenge, then reply with answer <count|id>."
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
                        Ui.section("Challenge", [
                            Ui.text("Challenge ${challenge_summary(model)}"),
                            Ui.text(challenge_prompt),
                            Ui.text("[Challenge] [Hint] [Next]"),
                        ]),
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
            Ui.action("challenge", "challenge", "Challenge"),
            Ui.action("hint", "hint", "Hint"),
            Ui.action("next", "next", "Next"),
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
    "{\"app_id\":\"core-graph\",\"events\":${U64.to_str(model.events)},\"last_participant\":${U64.to_str(model.last_participant)},\"last_payload\":${Line.json_quote(model.last_payload)},\"outcome\":${Line.json_quote(model.outcome)},\"objects\":[${o_j}],\"collections\":[${c_j}],\"transclusions\":[${t_j}],\"score\":${U64.to_str(model.game_banked + model.game_score)},\"challenge\":{\"status\":${Line.json_quote(model.game_status)},\"round\":${U64.to_str(model.game_round)},\"goal\":${U64.to_str(model.game_goal)},\"score\":${U64.to_str(model.game_score)},\"banked\":${U64.to_str(model.game_banked)},\"lives\":${U64.to_str(game_lives(model))},\"streak\":${U64.to_str(model.game_streak)},\"strikes\":${U64.to_str(model.game_strikes)}}}"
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
    hinted_no = if model.game_hinted { 1 } else { 0 }
    "{\"v\":\"CG1\",\"events\":${U64.to_str(model.events)},\"lp\":${U64.to_str(model.last_participant)},\"pl\":${Line.json_quote(model.last_payload)},\"outcome\":${Line.json_quote(model.outcome)},\"objects\":[${o_j}],\"collections\":[${c_j}],\"transclusions\":[${t_j}],\"game_status\":${Line.json_quote(model.game_status)},\"game_round\":${U64.to_str(model.game_round)},\"game_score\":${U64.to_str(model.game_score)},\"game_banked\":${U64.to_str(model.game_banked)},\"game_streak\":${U64.to_str(model.game_streak)},\"game_strikes\":${U64.to_str(model.game_strikes)},\"game_goal\":${U64.to_str(model.game_goal)},\"game_step\":${U64.to_str(model.game_step)},\"game_hinted\":${U64.to_str(hinted_no)}}"
}

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => init(0)
    Ok(doc) =>
        if RocJson.get_string_or(doc, "v", "") != "CG1" {
            init(0)
        } else {
            objs = List.map(RocJson.get_array_or(doc, "objects", []), |i| {
                id: RocJson.get_string_or(i, "id", ""),
                title: RocJson.get_string_or(i, "title", ""),
                body: RocJson.get_string_or(i, "body", ""),
                owner: RocJson.get_string_or(i, "owner", ""),
                policy: RocJson.get_string_or(i, "policy", ""),
                parents: List.map(RocJson.get_array_or(i, "parents", []), as_str_or_empty),
            })
            cols = List.map(RocJson.get_array_or(doc, "collections", []), |i| {
                id: RocJson.get_string_or(i, "id", ""),
                title: RocJson.get_string_or(i, "title", ""),
                members: List.map(RocJson.get_array_or(i, "members", []), as_str_or_empty),
            })
            trs = List.map(RocJson.get_array_or(doc, "transclusions", []), |i| {
                link_id: RocJson.get_string_or(i, "link_id", ""),
                source_id: RocJson.get_string_or(i, "source_id", ""),
                target_id: RocJson.get_string_or(i, "target_id", ""),
                kind: RocJson.get_string_or(i, "kind", ""),
                pinned_body: RocJson.get_string_or(i, "pinned_body", ""),
            })
            # Challenge fields are additive: legacy CG1 snapshots without
            # them restore to an idle game with zeroed score/round.
            status2 = if RocJson.get_string_or(doc, "game_status", "") == "" { "idle" } else { RocJson.get_string_or(doc, "game_status", "") }
            hinted2 = if RocJson.get_number_u64_or(doc, "game_hinted", 0) != 0 { Bool.True } else { Bool.False }
            {
                objects: objs,
                collections: cols,
                transclusions: trs,
                events: RocJson.get_number_u64_or(doc, "events", 0),
                last_participant: RocJson.get_number_u64_or(doc, "lp", 0),
                last_payload: RocJson.get_string_or(doc, "pl", ""),
                outcome: RocJson.get_string_or(doc, "outcome", ""),
                stdio_reply: "READY core-graph",
                game_status: status2,
                game_round: RocJson.get_number_u64_or(doc, "game_round", 0),
                game_score: RocJson.get_number_u64_or(doc, "game_score", 0),
                game_banked: RocJson.get_number_u64_or(doc, "game_banked", 0),
                game_streak: RocJson.get_number_u64_or(doc, "game_streak", 0),
                game_strikes: RocJson.get_number_u64_or(doc, "game_strikes", 0),
                game_goal: RocJson.get_number_u64_or(doc, "game_goal", 0),
                game_step: RocJson.get_number_u64_or(doc, "game_step", 0),
                game_hinted: hinted2,
            }
        }
}

# --- Shared helpers --------------------------------------------------------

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

# Challenge win: deterministic round 1 answers (public count, correct
# parent, visible collection members, public count) reach the goal with a
# growing streak; view and records expose goal/score/lives/streak/round.
expect {
    m1 = stdio_update(init(0), "challenge")
    m2 = stdio_update(m1, "answer 5")
    m3 = stdio_update(m2, "answer oak-4")
    m4 = stdio_update(m3, "answer 6")
    won = stdio_update(m4, "answer 7")
    m1.game_status == "playing"
    and m1.game_round == 1
    and m1.game_goal == 50
    and Str.contains(stdio_view(m1), "CHALLENGE")
    and m2.game_score == 10
    and m3.game_score == 25
    and m4.game_score == 45
    and won.game_status == "won"
    and won.game_score == 70
    and won.game_streak == 4
    and won.game_strikes == 0
    and Str.starts_with(stdio_view(won), "WIN")
    and Str.contains(view(won), "round=1")
    and Str.contains(view(won), "goal=50")
    and Str.contains(view(won), "score=70")
    and Str.contains(view(won), "lives=3")
    and Str.contains(view(won), "streak=4")
    and Str.contains(view(won), "[Challenge] [Hint] [Next]")
    and Str.contains(view(won), "\"challenge\"")
    and Str.contains(view(won), "\"hint\"")
    and Str.contains(view(won), "\"next\"")
    and Str.contains(records(won), "\"score\":70")
}

# Challenge lose: three wrong answers take three strikes and lose the
# round; next is then available and starts a harder round.
expect {
    m1 = stdio_update(init(0), "challenge")
    m2 = stdio_update(m1, "answer 999")
    m3 = stdio_update(m2, "answer 999")
    lost = stdio_update(m3, "answer 999")
    harder = stdio_update(lost, "next")
    m2.game_strikes == 1
    and m2.game_streak == 0
    and Str.contains(stdio_view(m2), "WRONG")
    and lost.game_status == "lost"
    and lost.game_strikes == 3
    and game_lives(lost) == 0
    and Str.starts_with(stdio_view(lost), "LOSE")
    and Str.contains(view(lost), "lives=0")
    and harder.game_status == "playing"
    and harder.game_round == 2
    and harder.game_goal == 80
    and harder.game_banked == 0
}

# Challenge hint: costs 5 points once per question, gives a real clue
# about parent links, and the clue itself does not state the answer.
expect {
    m1 = stdio_update(init(0), "challenge")
    m2 = stdio_update(m1, "answer 5")
    hinted = stdio_update(m2, "hint")
    hinted_again = stdio_update(hinted, "hint")
    m2.game_score == 10
    and hinted.game_score == 5
    and hinted.game_streak == 1
    and Str.contains(stdio_view(hinted), "HINT cost=5")
    and Str.contains(stdio_view(hinted), "parent links")
    and !Str.contains(hint_text(m2), expected_answer(m2))
    and hinted_again.game_score == 5
    and Str.contains(stdio_view(hinted_again), "no extra cost")
}

# Challenge next after a win banks the score and escalates: round 2 has a
# higher goal and pays more points for its first correct answer.
expect {
    m1 = stdio_update(init(0), "challenge")
    m2 = stdio_update(m1, "answer 5")
    m3 = stdio_update(m2, "answer oak-4")
    m4 = stdio_update(m3, "answer 6")
    won = stdio_update(m4, "answer 7")
    early_next = stdio_update(m2, "next")
    harder = stdio_update(won, "next")
    scored = stdio_update(harder, "answer 6")
    Str.starts_with(stdio_view(early_next), "ERR:")
    and early_next.game_round == 1
    and harder.game_status == "playing"
    and harder.game_round == 2
    and harder.game_goal == 80
    and harder.game_score == 0
    and harder.game_banked == 70
    and harder.game_streak == 0
    and harder.game_strikes == 0
    and Str.contains(stdio_view(harder), "NEXT banked=70")
    and Str.contains(records(harder), "\"score\":70")
    and scored.game_score == 15
}

# Legacy restore: a pre-challenge CG1 snapshot (no game fields) restores
# its graph with an idle, zeroed game that can still start; a new snapshot
# round-trips the in-progress challenge state additively.
expect {
    legacy = "{\"v\":\"CG1\",\"events\":3,\"lp\":1,\"pl\":\"\",\"outcome\":\"object-saved\",\"objects\":[{\"id\":\"n1\",\"uri\":\"id://n1\",\"title\":\"n1\",\"body\":\"hi\",\"owner\":\"alice\",\"policy\":\"public\",\"parents\":[]}],\"collections\":[],\"transclusions\":[]}"
    restored = restore(legacy)
    started = stdio_update(restored, "challenge")
    m1 = stdio_update(init(0), "challenge")
    m2 = stdio_update(m1, "answer 5")
    m3 = stdio_update(m2, "hint")
    round_tripped = restore(snapshot(m3))
    List.len(restored.objects) == 1
    and restored.events == 3
    and restored.game_status == "idle"
    and restored.game_round == 0
    and restored.game_score == 0
    and restored.game_goal == 0
    and started.game_status == "playing"
    and started.game_round == 1
    and round_tripped.game_status == "playing"
    and round_tripped.game_round == 1
    and round_tripped.game_score == 5
    and round_tripped.game_step == 1
    and round_tripped.game_hinted == Bool.True
}

# Challenge quit goes back to the graph commands without losing objects;
# quitting again outside the game keeps the original BYE behaviour.
expect {
    m1 = stdio_update(init(0), "object n1 hello")
    m2 = stdio_update(m1, "challenge")
    back = stdio_update(m2, "quit")
    bye = stdio_update(back, "quit")
    idle_answer = stdio_update(back, "answer 5")
    back.game_status == "idle"
    and List.len(back.objects) == 1
    and Str.contains(stdio_view(back), "CHALLENGE_QUIT back to core-graph")
    and stdio_view(bye) == "BYE"
    and Str.starts_with(stdio_view(idle_answer), "ERR:")
}
