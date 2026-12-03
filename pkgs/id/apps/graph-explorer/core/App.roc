import lib.Line
import lib.RocJson
import lib.Ui

## Obsidian-style D5 Polar Radial Graph Explorer in pure Roc.
##
## Features:
## - D5 polar radial layout (`0..65535` integer polar angles, `ring == hop`,
##   focus at `ring: 0, angle: 0`, zero per-ring angle collisions).
## - Deterministic canonical sorting (permutation invariant: reversed input
##   objects and links produce byte-identical frames and coordinates).
## - Read-authority filtering & zero existence oracle: private unreadable
##   objects are omitted; private vs nonexistent focus yields byte-identical
##   `focus_unavailable`.
## - Validation: `radius` in `1..4` (`radius_out_of_range`), `budget` in
##   `1..2000` (`budget_out_of_range`), `supersede` verb (`verb_not_drawable`).
## - Tracks `cuts: { budget, radius }`, per-node `more` counter,
##   `ignored_supersedes`, `skipped_unknown_verbs`, `claims_untrusted`, and
##   `edited` badge on valid author supersede.
## - All 5 canonical intents (`identify`, `identify-link`, `open`,
##   `inspect-link`, `focus`) with `frame_changes: true` ONLY on `focus`.
## - §6 plain-text List/Tree floor (`<- reply:`, `-> quote:`, `also linked:`)
##   with zero `0x1B` bytes.

GraphObj : {
    id : Str,
    kind : Str,
    label : Str,
    author : Str,
    created_claim : Str,
    readable_by : List(Str),
}

GraphLink : {
    id : Str,
    verb : Str,
    source : Str,
    target : Str,
    author : Str,
    created_claim : Str,
    readable_by : List(Str),
}

FrameNode : {
    id : Str,
    head_id : Str,
    kind : Str,
    label : Str,
    author : Str,
    created_claim : Str,
    hop : U64,
    ring : U64,
    angle : U64,
    more : U64,
    badges : List(Str),
    parent_id : Str,
    tree_edge_id : Str,
}

FrameEdge : {
    id : Str,
    verb : Str,
    source : Str,
    target : Str,
    author : Str,
    created_claim : Str,
    is_tree : Bool,
}

Frame : {
    ok : Bool,
    error : Str,
    viewer : Str,
    focus : Str,
    radius : U64,
    budget : U64,
    claims_untrusted : Bool,
    cuts_budget : Bool,
    cuts_radius : Bool,
    ignored_supersedes : List(Str),
    skipped_unknown_verbs : U64,
    nodes : List(FrameNode),
    edges : List(FrameEdge),
    tree_floor : Str,
}

IntentResult : {
    intent : Str,
    target_id : Str,
    ok : Bool,
    error : Str,
    frame_changes : Bool,
    claim_untrusted : Bool,
    uri_shape : Str,
}

Model : {
    viewer : Str,
    focus : Str,
    radius : U64,
    budget : U64,
    verb_filter : Str,
    since : Str,
    history : List(Str),
    frame : Frame,
    last_intent : IntentResult,
    last_error : Str,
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

# --- Seeded Canonical D5 Dataset -------------------------------------------

default_objects : List(GraphObj)
default_objects = [
    {
        id: "obj-root",
        kind: "note",
        label: "Root Topic",
        author: "alice",
        created_claim: "2026-11-01T10:00:00Z",
        readable_by: ["alice", "bob"],
    },
    {
        id: "obj-root-v2",
        kind: "note",
        label: "Root Topic (Edited)",
        author: "alice",
        created_claim: "2026-11-02T10:00:00Z",
        readable_by: ["alice", "bob"],
    },
    {
        id: "obj-reply-1",
        kind: "note",
        label: "Bob Reply",
        author: "bob",
        created_claim: "2026-11-03T10:00:00Z",
        readable_by: ["alice", "bob"],
    },
    {
        id: "obj-quote-1",
        kind: "note",
        label: "Quoted Spec",
        author: "alice",
        created_claim: "2026-11-04T10:00:00Z",
        readable_by: ["alice", "bob"],
    },
    {
        id: "obj-embed-1",
        kind: "note",
        label: "Embedded Diagram",
        author: "bob",
        created_claim: "2026-11-05T10:00:00Z",
        readable_by: ["alice", "bob"],
    },
    {
        id: "obj-hop2-1",
        kind: "note",
        label: "Deep Citation",
        author: "bob",
        created_claim: "2026-11-06T10:00:00Z",
        readable_by: ["alice", "bob"],
    },
    {
        id: "obj-hop3-1",
        kind: "note",
        label: "Horizon Node",
        author: "bob",
        created_claim: "2026-11-07T10:00:00Z",
        readable_by: ["alice", "bob"],
    },
    {
        id: "obj-private",
        kind: "note",
        label: "Alice Private Draft",
        author: "alice",
        created_claim: "2026-11-03T12:00:00Z",
        readable_by: ["alice"],
    },
    {
        id: "obj-hijack",
        kind: "note",
        label: "Cross-Author Spoof",
        author: "mallory",
        created_claim: "2026-11-03T15:00:00Z",
        readable_by: ["alice", "bob", "mallory"],
    },
]

default_links : List(GraphLink)
default_links = [
    {
        id: "lnk-sup-ok",
        verb: "supersede",
        source: "obj-root-v2",
        target: "obj-root",
        author: "alice",
        created_claim: "2026-11-02T10:05:00Z",
        readable_by: ["alice", "bob"],
    },
    {
        id: "lnk-sup-bad",
        verb: "supersede",
        source: "obj-hijack",
        target: "obj-root",
        author: "mallory",
        created_claim: "2026-11-03T15:05:00Z",
        readable_by: ["alice", "bob", "mallory"],
    },
    {
        id: "lnk-reply-1",
        verb: "reply",
        source: "obj-reply-1",
        target: "obj-root",
        author: "bob",
        created_claim: "2026-11-03T10:05:00Z",
        readable_by: ["alice", "bob"],
    },
    {
        id: "lnk-quote-1",
        verb: "quote",
        source: "obj-root",
        target: "obj-quote-1",
        author: "alice",
        created_claim: "2026-11-04T10:05:00Z",
        readable_by: ["alice", "bob"],
    },
    {
        id: "lnk-embed-1",
        verb: "embed",
        source: "obj-root",
        target: "obj-embed-1",
        author: "bob",
        created_claim: "2026-11-05T10:05:00Z",
        readable_by: ["alice", "bob"],
    },
    {
        id: "lnk-cross-1",
        verb: "quote",
        source: "obj-reply-1",
        target: "obj-quote-1",
        author: "bob",
        created_claim: "2026-11-05T12:00:00Z",
        readable_by: ["alice", "bob"],
    },
    {
        id: "lnk-hop2-1",
        verb: "reply",
        source: "obj-hop2-1",
        target: "obj-reply-1",
        author: "bob",
        created_claim: "2026-11-06T10:05:00Z",
        readable_by: ["alice", "bob"],
    },
    {
        id: "lnk-hop3-1",
        verb: "quote",
        source: "obj-hop2-1",
        target: "obj-hop3-1",
        author: "bob",
        created_claim: "2026-11-07T10:05:00Z",
        readable_by: ["alice", "bob"],
    },
    {
        id: "lnk-priv-1",
        verb: "reply",
        source: "obj-private",
        target: "obj-root",
        author: "alice",
        created_claim: "2026-11-03T12:05:00Z",
        readable_by: ["alice"],
    },
    {
        id: "lnk-unknown-1",
        verb: "teleport",
        source: "obj-reply-1",
        target: "obj-embed-1",
        author: "bob",
        created_claim: "2026-11-05T14:00:00Z",
        readable_by: ["alice", "bob"],
    },
]

empty_intent : IntentResult
empty_intent = {
    intent: "",
    target_id: "",
    ok: Bool.True,
    error: "",
    frame_changes: Bool.False,
    claim_untrusted: Bool.False,
    uri_shape: "",
}

init : U64 -> Model
init = |_seed| {
    f = build_d5_frame(default_objects, default_links, "bob", "obj-root", 2, 50, "", "")
    lines = split_lines_str(f.tree_floor)
    {
        viewer: "bob",
        focus: "obj-root",
        radius: 2,
        budget: 50,
        verb_filter: "",
        since: "",
        history: [],
        frame: f,
        last_intent: empty_intent,
        last_error: "",
        steps: 0,
        last_reply: "READY graph-explorer viewer=bob focus=obj-root nodes=${U64.to_str(List.len(f.nodes))}",
        stdio_lines: lines,
    }
}

wants : Model -> Str
wants = |_model| "{}"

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
            "render" => {
                lines = if model.frame.ok {
                    split_lines_str(model.frame.tree_floor)
                } else {
                    ["ERR: ${model.frame.error}"]
                }
                {
                    ..model,
                    steps: model.steps + 1,
                    last_reply: "RENDER nodes=${U64.to_str(List.len(model.frame.nodes))} edges=${U64.to_str(List.len(model.frame.edges))}",
                    stdio_lines: lines,
                }
            }
            "intent" => {
                split1 = split_first_word(split0.rest)
                apply_intent(model, lower_ascii(split1.first), split_first_word(split1.rest).first)
            }
            "identify" => apply_intent(model, "identify", split_first_word(split0.rest).first)
            "identify-link" => apply_intent(model, "identify-link", split_first_word(split0.rest).first)
            "open" => apply_intent(model, "open", split_first_word(split0.rest).first)
            "inspect-link" => apply_intent(model, "inspect-link", split_first_word(split0.rest).first)
            "focus" => apply_intent(model, "focus", split_first_word(split0.rest).first)
            "back" => apply_back(model)
            "zoom" => apply_zoom(model, split_first_word(split0.rest).first)
            "budget" => apply_budget(model, split_first_word(split0.rest).first)
            "expand" => apply_expand(model, split_first_word(split0.rest).first)
            "filter" => apply_filter(model, split_first_word(split0.rest).first)
            "viewer" => apply_viewer(model, split_first_word(split0.rest).first)
            "since" => apply_since(model, split_first_word(split0.rest).first)
            "quit" => {
                ..model,
                steps: model.steps + 1,
                last_reply: "BYE",
                stdio_lines: ["BYE"],
            }
            "help" => {
                msg = "COMMANDS: render | intent <identify|identify-link|open|inspect-link|focus> <id> | back | zoom <1..4> | budget <1..2000> | expand <id> | filter <verb|all> | viewer <name> | since <iso|none> | quit"
                { ..model, steps: model.steps + 1, last_reply: msg, stdio_lines: [msg] }
            }
            _ => {
                msg = "ERR: unknown_command"
                { ..model, last_error: "unknown_command", steps: model.steps + 1, last_reply: msg, stdio_lines: [msg] }
            }
        }
    }
}

apply_intent : Model, Str, Str -> Model
apply_intent = |model, intent_name, target_id| {
    match intent_name {
        "identify" => {
            found = find_frame_node(model.frame.nodes, target_id)
            match found {
                Ok(n) => {
                    res = {
                        intent: "identify",
                        target_id: n.id,
                        ok: Bool.True,
                        error: "",
                        frame_changes: Bool.False,
                        claim_untrusted: Bool.True,
                        uri_shape: "obj",
                    }
                    reply = "INTENT identify target=${n.id} frame_changes=false claim_untrusted=true uri_shape=obj"
                    { ..model, last_intent: res, last_error: "", steps: model.steps + 1, last_reply: reply, stdio_lines: [reply] }
                }
                Err(_) => intent_unavailable(model, "identify")
            }
        }
        "identify-link" => {
            match find_frame_edge(model.frame.edges, target_id) {
                Ok(e) => {
                    res = {
                        intent: "identify-link",
                        target_id: e.id,
                        ok: Bool.True,
                        error: "",
                        frame_changes: Bool.False,
                        claim_untrusted: Bool.True,
                        uri_shape: "obj",
                    }
                    reply = "INTENT identify-link target=${e.id} frame_changes=false claim_untrusted=true uri_shape=obj"
                    { ..model, last_intent: res, last_error: "", steps: model.steps + 1, last_reply: reply, stdio_lines: [reply] }
                }
                Err(_) => intent_unavailable(model, "identify-link")
            }
        }
        "open" => {
            match find_frame_node(model.frame.nodes, target_id) {
                Ok(n) => {
                    shape = if List.any(n.badges, |b| b == "edited") { "head" } else { "obj" }
                    res = {
                        intent: "open",
                        target_id: n.id,
                        ok: Bool.True,
                        error: "",
                        frame_changes: Bool.False,
                        claim_untrusted: Bool.False,
                        uri_shape: shape,
                    }
                    reply = "INTENT open target=${n.id} frame_changes=false uri_shape=${shape}"
                    { ..model, last_intent: res, last_error: "", steps: model.steps + 1, last_reply: reply, stdio_lines: [reply] }
                }
                Err(_) => intent_unavailable(model, "open")
            }
        }
        "inspect-link" => {
            match find_frame_edge(model.frame.edges, target_id) {
                Ok(e) => {
                    res = {
                        intent: "inspect-link",
                        target_id: e.id,
                        ok: Bool.True,
                        error: "",
                        frame_changes: Bool.False,
                        claim_untrusted: Bool.False,
                        uri_shape: "obj",
                    }
                    reply = "INTENT inspect-link target=${e.id} frame_changes=false uri_shape=obj"
                    { ..model, last_intent: res, last_error: "", steps: model.steps + 1, last_reply: reply, stdio_lines: [reply] }
                }
                Err(_) => intent_unavailable(model, "inspect-link")
            }
        }
        "focus" => {
            next_frame = build_d5_frame(
                default_objects,
                default_links,
                model.viewer,
                target_id,
                model.radius,
                model.budget,
                model.verb_filter,
                model.since,
            )
            if !next_frame.ok {
                # Zero existence oracle: identical error response for private vs nonexistent
                res = {
                    intent: "focus",
                    target_id: "",
                    ok: Bool.False,
                    error: next_frame.error,
                    frame_changes: Bool.False,
                    claim_untrusted: Bool.False,
                    uri_shape: "",
                }
                msg = "ERR: ${next_frame.error}"
                {
                    ..model,
                    last_intent: res,
                    last_error: next_frame.error,
                    steps: model.steps + 1,
                    last_reply: msg,
                    stdio_lines: [msg],
                }
            } else {
                next_hist = if next_frame.focus != model.focus {
                    List.append(model.history, model.focus)
                } else {
                    model.history
                }
                res = {
                    intent: "focus",
                    target_id: next_frame.focus,
                    ok: Bool.True,
                    error: "",
                    frame_changes: Bool.True,
                    claim_untrusted: Bool.False,
                    uri_shape: "frame",
                }
                reply = "INTENT focus target=${next_frame.focus} frame_changes=true nodes=${U64.to_str(List.len(next_frame.nodes))}"
                {
                    ..model,
                    focus: next_frame.focus,
                    history: next_hist,
                    frame: next_frame,
                    last_intent: res,
                    last_error: "",
                    steps: model.steps + 1,
                    last_reply: reply,
                    stdio_lines: split_lines_str(next_frame.tree_floor),
                }
            }
        }
        _ => {
            msg = "ERR: unknown_intent"
            { ..model, last_error: "unknown_intent", steps: model.steps + 1, last_reply: msg, stdio_lines: [msg] }
        }
    }
}

intent_unavailable : Model, Str -> Model
intent_unavailable = |model, intent_name| {
    res = {
        intent: intent_name,
        target_id: "",
        ok: Bool.False,
        error: "target_unavailable",
        frame_changes: Bool.False,
        claim_untrusted: Bool.False,
        uri_shape: "",
    }
    msg = "ERR: target_unavailable"
    { ..model, last_intent: res, last_error: "target_unavailable", steps: model.steps + 1, last_reply: msg, stdio_lines: [msg] }
}

apply_back : Model -> Model
apply_back = |model| {
    hlen = List.len(model.history)
    if hlen == 0 {
        msg = "BACK empty"
        { ..model, last_error: "", steps: model.steps + 1, last_reply: msg, stdio_lines: [msg] }
    } else {
        prev = List.get(model.history, hlen - 1) ?? model.focus
        trimmed = List.sublist(model.history, { start: 0, len: hlen - 1 })
        next_frame = build_d5_frame(
            default_objects,
            default_links,
            model.viewer,
            prev,
            model.radius,
            model.budget,
            model.verb_filter,
            model.since,
        )
        reply = "BACK focus=${prev} nodes=${U64.to_str(List.len(next_frame.nodes))}"
        {
            ..model,
            focus: prev,
            history: trimmed,
            frame: next_frame,
            last_error: "",
            steps: model.steps + 1,
            last_reply: reply,
            stdio_lines: split_lines_str(next_frame.tree_floor),
        }
    }
}

apply_zoom : Model, Str -> Model
apply_zoom = |model, raw_r| {
    match parse_u64_strict(raw_r) {
        Ok(r) if r >= 1 and r <= 4 => {
            next_frame = build_d5_frame(
                default_objects,
                default_links,
                model.viewer,
                model.focus,
                r,
                model.budget,
                model.verb_filter,
                model.since,
            )
            reply = "ZOOM radius=${U64.to_str(r)} nodes=${U64.to_str(List.len(next_frame.nodes))}"
            {
                ..model,
                radius: r,
                frame: next_frame,
                last_error: "",
                steps: model.steps + 1,
                last_reply: reply,
                stdio_lines: split_lines_str(next_frame.tree_floor),
            }
        }
        _ => {
            msg = "ERR: radius_out_of_range"
            { ..model, last_error: "radius_out_of_range", steps: model.steps + 1, last_reply: msg, stdio_lines: [msg] }
        }
    }
}

apply_budget : Model, Str -> Model
apply_budget = |model, raw_b| {
    match parse_u64_strict(raw_b) {
        Ok(b) if b >= 1 and b <= 2000 => {
            next_frame = build_d5_frame(
                default_objects,
                default_links,
                model.viewer,
                model.focus,
                model.radius,
                b,
                model.verb_filter,
                model.since,
            )
            reply = "BUDGET budget=${U64.to_str(b)} nodes=${U64.to_str(List.len(next_frame.nodes))}"
            {
                ..model,
                budget: b,
                frame: next_frame,
                last_error: "",
                steps: model.steps + 1,
                last_reply: reply,
                stdio_lines: split_lines_str(next_frame.tree_floor),
            }
        }
        _ => {
            msg = "ERR: budget_out_of_range"
            { ..model, last_error: "budget_out_of_range", steps: model.steps + 1, last_reply: msg, stdio_lines: [msg] }
        }
    }
}

apply_expand : Model, Str -> Model
apply_expand = |model, target_id| {
    next_r = if model.radius < 4 { model.radius + 1 } else { 4 }
    next_focus = if target_id == "" { model.focus } else { target_id }
    next_frame = build_d5_frame(
        default_objects,
        default_links,
        model.viewer,
        next_focus,
        next_r,
        model.budget,
        model.verb_filter,
        model.since,
    )
    if !next_frame.ok {
        msg = "ERR: ${next_frame.error}"
        { ..model, last_error: next_frame.error, steps: model.steps + 1, last_reply: msg, stdio_lines: [msg] }
    } else {
        next_hist = if next_frame.focus != model.focus { List.append(model.history, model.focus) } else { model.history }
        reply = "EXPAND focus=${next_frame.focus} radius=${U64.to_str(next_r)} nodes=${U64.to_str(List.len(next_frame.nodes))}"
        {
            ..model,
            focus: next_frame.focus,
            radius: next_r,
            history: next_hist,
            frame: next_frame,
            last_error: "",
            steps: model.steps + 1,
            last_reply: reply,
            stdio_lines: split_lines_str(next_frame.tree_floor),
        }
    }
}

apply_filter : Model, Str -> Model
apply_filter = |model, raw_verb| {
    v = lower_ascii(raw_verb)
    if v == "supersede" {
        msg = "ERR: verb_not_drawable"
        { ..model, last_error: "verb_not_drawable", steps: model.steps + 1, last_reply: msg, stdio_lines: [msg] }
    } else {
        next_filter = if v == "" or v == "all" or v == "none" { "" } else { v }
        next_frame = build_d5_frame(
            default_objects,
            default_links,
            model.viewer,
            model.focus,
            model.radius,
            model.budget,
            next_filter,
            model.since,
        )
        label = if next_filter == "" { "all" } else { next_filter }
        reply = "FILTER verb=${label} edges=${U64.to_str(List.len(next_frame.edges))}"
        {
            ..model,
            verb_filter: next_filter,
            frame: next_frame,
            last_error: "",
            steps: model.steps + 1,
            last_reply: reply,
            stdio_lines: split_lines_str(next_frame.tree_floor),
        }
    }
}

apply_viewer : Model, Str -> Model
apply_viewer = |model, raw_v| {
    v = if raw_v == "" { "bob" } else { raw_v }
    next_frame = build_d5_frame(
        default_objects,
        default_links,
        v,
        model.focus,
        model.radius,
        model.budget,
        model.verb_filter,
        model.since,
    )
    if !next_frame.ok {
        msg = "ERR: ${next_frame.error}"
        { ..model, viewer: v, frame: next_frame, last_error: next_frame.error, steps: model.steps + 1, last_reply: msg, stdio_lines: [msg] }
    } else {
        reply = "VIEWER ${v} nodes=${U64.to_str(List.len(next_frame.nodes))}"
        {
            ..model,
            viewer: v,
            frame: next_frame,
            last_error: "",
            steps: model.steps + 1,
            last_reply: reply,
            stdio_lines: split_lines_str(next_frame.tree_floor),
        }
    }
}

apply_since : Model, Str -> Model
apply_since = |model, raw_s| {
    low = lower_ascii(raw_s)
    next_since = if low == "" or low == "none" or low == "all" { "" } else { raw_s }
    next_frame = build_d5_frame(
        default_objects,
        default_links,
        model.viewer,
        model.focus,
        model.radius,
        model.budget,
        model.verb_filter,
        next_since,
    )
    label = if next_since == "" { "none" } else { next_since }
    reply = "SINCE ${label} claims_untrusted=${bool_to_str(next_frame.claims_untrusted)}"
    {
        ..model,
        since: next_since,
        frame: next_frame,
        last_error: "",
        steps: model.steps + 1,
        last_reply: reply,
        stdio_lines: split_lines_str(next_frame.tree_floor),
    }
}

# --- Pure D5 Polar Radial Layout Engine ------------------------------------

is_drawable_verb : Str -> Bool
is_drawable_verb = |v|
    v == "reply" or v == "quote" or v == "embed" or v == "cite" or v == "mention" or v == "link" or v == "tag"

can_read : List(Str), Str -> Bool
can_read = |readers, viewer| List.any(readers, |r| r == viewer or r == "*")

error_frame : Str -> Frame
error_frame = |code| {
    ok: Bool.False,
    error: code,
    viewer: "",
    focus: "",
    radius: 0,
    budget: 0,
    claims_untrusted: Bool.False,
    cuts_budget: Bool.False,
    cuts_radius: Bool.False,
    ignored_supersedes: [],
    skipped_unknown_verbs: 0,
    nodes: [],
    edges: [],
    tree_floor: "",
}

SupPair : { src : Str, root : Str }

BfsNode : {
    id : Str,
    hop : U64,
    parent_id : Str,
    tree_edge_id : Str,
}

build_d5_frame : List(GraphObj), List(GraphLink), Str, Str, U64, U64, Str, Str -> Frame
build_d5_frame = |raw_objs, raw_links, viewer, focus_req, radius, budget, verb_filter, since| {
    if radius < 1 or radius > 4 {
        error_frame("radius_out_of_range")
    } else if budget < 1 or budget > 2000 {
        error_frame("budget_out_of_range")
    } else if lower_ascii(verb_filter) == "supersede" {
        error_frame("verb_not_drawable")
    } else {
        # Step 1: Canonical lexicographical sorting for permutation invariance
        sorted_objs = sort_objs(raw_objs)
        sorted_links = sort_links(raw_links)

        # Step 2: Read-authority filtering
        vis_objs = List.keep_if(sorted_objs, |o| can_read(o.readable_by, viewer))
        vis_obj_ids = List.map(vis_objs, |o| o.id)
        vis_links = List.keep_if(sorted_links, |l| {
            can_read(l.readable_by, viewer)
                and List.any(vis_obj_ids, |id| id == l.source)
                and List.any(vis_obj_ids, |id| id == l.target)
        })

        # Step 3: Supersede chain resolution & cross-author unauthorized supersede tracking
        sup_res = process_supersedes(vis_objs, vis_links)
        canonical_focus = resolve_root(sup_res.redirects, focus_req, 0)

        # Step 4: Check focus visibility (byte-identical focus_unavailable for private or missing!)
        match find_obj(vis_objs, canonical_focus) {
            Err(_) => error_frame("focus_unavailable")
            Ok(_) => {
                # Step 5: Filter drawable links, count skipped_unknown_verbs, apply verb & time filters
                claims_untrusted = since != ""
                link_pass = filter_drawable_links(vis_links, sup_res.redirects, verb_filter, since)
                drawable_links = link_pass.links

                # Step 6: Deterministic BFS up to radius and budget
                bfs = run_bfs(
                    [{ id: canonical_focus, hop: 0, parent_id: "", tree_edge_id: "" }],
                    0,
                    radius,
                    budget,
                    drawable_links,
                    Bool.False,
                )
                visited_ids = List.map(bfs.visited, |n| n.id)
                cuts_radius = has_radius_cut(bfs.visited, visited_ids, radius, drawable_links)

                # Step 7: Assign deterministic integer polar angles 0..=65535 per ring (zero collisions!)
                frame_nodes = assign_polar_coords(
                    bfs.visited,
                    visited_ids,
                    vis_objs,
                    sup_res.edited_roots,
                    sup_res.heads,
                    drawable_links,
                    0,
                    radius,
                    [],
                )

                # Step 8: Emit frame edges (tree vs non-tree) in sorted ID order
                tree_edge_ids = List.map(bfs.visited, |n| n.tree_edge_id)
                frame_edges = List.fold(drawable_links, [], |acc, l| {
                    if List.any(visited_ids, |x| x == l.source) and List.any(visited_ids, |x| x == l.target) {
                        is_t = List.any(tree_edge_ids, |tid| tid == l.id)
                        List.append(acc, {
                            id: l.id,
                            verb: l.verb,
                            source: l.source,
                            target: l.target,
                            author: l.author,
                            created_claim: l.created_claim,
                            is_tree: is_t,
                        })
                    } else {
                        acc
                    }
                })

                # Step 9: Render §6 plain-text List/Tree floor
                floor = render_tree_floor(canonical_focus, frame_nodes, frame_edges)

                {
                    ok: Bool.True,
                    error: "",
                    viewer: viewer,
                    focus: canonical_focus,
                    radius: radius,
                    budget: budget,
                    claims_untrusted: claims_untrusted,
                    cuts_budget: bfs.cuts_budget,
                    cuts_radius: cuts_radius,
                    ignored_supersedes: sup_res.ignored,
                    skipped_unknown_verbs: link_pass.skipped_unknown,
                    nodes: frame_nodes,
                    edges: frame_edges,
                    tree_floor: floor,
                }
            }
        }
    }
}

process_supersedes : List(GraphObj), List(GraphLink) -> { redirects : List(SupPair), edited_roots : List(Str), heads : List(SupPair), ignored : List(Str) }
process_supersedes = |objs, links| {
    List.fold(
        links,
        { redirects: [], edited_roots: [], heads: [], ignored: [] },
        |acc, l| {
            if l.verb != "supersede" {
                acc
            } else {
                src_auth = obj_author(objs, l.source)
                tgt_auth = obj_author(objs, l.target)
                if src_auth != "" and src_auth == tgt_auth and l.author == tgt_auth {
                    root_id = resolve_root(acc.redirects, l.target, 0)
                    next_redirs = List.append(acc.redirects, { src: l.source, root: root_id })
                    next_edited = add_unique_str(acc.edited_roots, root_id)
                    next_heads = upsert_sup_pair(acc.heads, root_id, l.source)
                    { redirects: next_redirs, edited_roots: next_edited, heads: next_heads, ignored: acc.ignored }
                } else {
                    { redirects: acc.redirects, edited_roots: acc.edited_roots, heads: acc.heads, ignored: List.append(acc.ignored, l.id) }
                }
            }
        },
    )
}

resolve_root : List(SupPair), Str, U64 -> Str
resolve_root = |redirects, id, depth| {
    if depth > 16 {
        id
    } else {
        match List.find_first(redirects, |p| p.src == id) {
            Ok(p) => resolve_root(redirects, p.root, depth + 1)
            Err(_) => id
        }
    }
}

upsert_sup_pair : List(SupPair), Str, Str -> List(SupPair)
upsert_sup_pair = |pairs, key, val| {
    if List.any(pairs, |p| p.src == key) {
        List.map(pairs, |p| if p.src == key { { src: key, root: val } } else { p })
    } else {
        List.append(pairs, { src: key, root: val })
    }
}

lookup_head : List(SupPair), Str -> Str
lookup_head = |heads, root_id| match List.find_first(heads, |p| p.src == root_id) {
    Ok(p) => p.root
    Err(_) => root_id
}

filter_drawable_links : List(GraphLink), List(SupPair), Str, Str -> { links : List(GraphLink), skipped_unknown : U64 }
filter_drawable_links = |links, redirects, verb_filter, since| {
    vf = lower_ascii(verb_filter)
    List.fold(links, { links: [], skipped_unknown: 0 }, |acc, l| {
        if l.verb == "supersede" {
            acc
        } else if !is_drawable_verb(l.verb) {
            { links: acc.links, skipped_unknown: acc.skipped_unknown + 1 }
        } else if vf != "" and l.verb != vf {
            acc
        } else if since != "" and str_lt(l.created_claim, since) {
            acc
        } else {
            s_root = resolve_root(redirects, l.source, 0)
            t_root = resolve_root(redirects, l.target, 0)
            if s_root == t_root {
                acc
            } else {
                rewritten = { ..l, source: s_root, target: t_root }
                { links: List.append(acc.links, rewritten), skipped_unknown: acc.skipped_unknown }
            }
        }
    })
}

NeighborEdge : { neighbor_id : Str, edge_id : Str }

neighbors_of : Str, List(GraphLink) -> List(NeighborEdge)
neighbors_of = |node_id, links| {
    raw = List.fold(links, [], |acc, l| {
        if l.source == node_id {
            List.append(acc, { neighbor_id: l.target, edge_id: l.id })
        } else if l.target == node_id {
            List.append(acc, { neighbor_id: l.source, edge_id: l.id })
        } else {
            acc
        }
    })
    sort_neighbors(raw)
}

run_bfs : List(BfsNode), U64, U64, U64, List(GraphLink), Bool -> { visited : List(BfsNode), cuts_budget : Bool }
run_bfs = |visited, cur_hop, radius, budget, links, cuts_budget| {
    if cur_hop >= radius {
        { visited: visited, cuts_budget: cuts_budget }
    } else {
        frontier = List.keep_if(visited, |n| n.hop == cur_hop)
        step = List.fold(frontier, { visited: visited, cuts_budget: cuts_budget }, |st, parent| {
            nbrs = neighbors_of(parent.id, links)
            List.fold(nbrs, st, |inner, nb| {
                if List.any(inner.visited, |v| v.id == nb.neighbor_id) {
                    inner
                } else if List.len(inner.visited) >= budget {
                    { visited: inner.visited, cuts_budget: Bool.True }
                } else {
                    node = {
                        id: nb.neighbor_id,
                        hop: cur_hop + 1,
                        parent_id: parent.id,
                        tree_edge_id: nb.edge_id,
                    }
                    { visited: List.append(inner.visited, node), cuts_budget: inner.cuts_budget }
                }
            })
        })
        run_bfs(step.visited, cur_hop + 1, radius, budget, links, step.cuts_budget)
    }
}

has_radius_cut : List(BfsNode), List(Str), U64, List(GraphLink) -> Bool
has_radius_cut = |visited, visited_ids, radius, links| {
    outer = List.keep_if(visited, |n| n.hop == radius)
    List.any(outer, |n| {
        nbrs = neighbors_of(n.id, links)
        List.any(nbrs, |nb| !List.any(visited_ids, |vid| vid == nb.neighbor_id))
    })
}

count_more_for : Str, List(Str), List(GraphLink) -> U64
count_more_for = |node_id, visited_ids, links| {
    nbrs = neighbors_of(node_id, links)
    unvis = List.fold(nbrs, [], |acc, nb| {
        if List.any(visited_ids, |vid| vid == nb.neighbor_id) {
            acc
        } else {
            add_unique_str(acc, nb.neighbor_id)
        }
    })
    List.len(unvis)
}

assign_polar_coords : List(BfsNode), List(Str), List(GraphObj), List(Str), List(SupPair), List(GraphLink), U64, U64, List(FrameNode) -> List(FrameNode)
assign_polar_coords = |visited, visited_ids, objs, edited_roots, heads, links, ring, max_ring, acc| {
    if ring > max_ring {
        acc
    } else {
        ring_raw = List.keep_if(visited, |n| n.hop == ring)
        ring_sorted = sort_ring_nodes(ring_raw, acc)
        k = List.len(ring_sorted)
        ring_placed = place_ring_nodes(ring_sorted, 0, k, visited_ids, objs, edited_roots, heads, links, [])
        assign_polar_coords(visited, visited_ids, objs, edited_roots, heads, links, ring + 1, max_ring, List.concat(acc, ring_placed))
    }
}

place_ring_nodes : List(BfsNode), U64, U64, List(Str), List(GraphObj), List(Str), List(SupPair), List(GraphLink), List(FrameNode) -> List(FrameNode)
place_ring_nodes = |nodes, idx, k, visited_ids, objs, edited_roots, heads, links, acc| {
    if idx >= k {
        acc
    } else {
        match List.get(nodes, idx) {
            Err(_) => acc
            Ok(bn) => {
                angle = if bn.hop == 0 or k == 0 {
                    0
                } else {
                    (idx * 65536) / k
                }
                head_id = lookup_head(heads, bn.id)
                badges = if List.any(edited_roots, |r| r == bn.id) { ["edited"] } else { [] }
                obj_info = match find_obj(objs, head_id) {
                    Ok(o) => o
                    Err(_) => match find_obj(objs, bn.id) {
                        Ok(o2) => o2
                        Err(_) => { id: bn.id, kind: "note", label: bn.id, author: "", created_claim: "", readable_by: [] }
                    }
                }
                fn_node = {
                    id: bn.id,
                    head_id: head_id,
                    kind: obj_info.kind,
                    label: obj_info.label,
                    author: obj_info.author,
                    created_claim: obj_info.created_claim,
                    hop: bn.hop,
                    ring: bn.hop,
                    angle: angle,
                    more: count_more_for(bn.id, visited_ids, links),
                    badges: badges,
                    parent_id: bn.parent_id,
                    tree_edge_id: bn.tree_edge_id,
                }
                place_ring_nodes(nodes, idx + 1, k, visited_ids, objs, edited_roots, heads, links, List.append(acc, fn_node))
            }
        }
    }
}

parent_angle_of : List(FrameNode), Str -> U64
parent_angle_of = |placed, pid| match List.find_first(placed, |n| n.id == pid) {
    Ok(n) => n.angle
    Err(_) => 0
}

sort_ring_nodes : List(BfsNode), List(FrameNode) -> List(BfsNode)
sort_ring_nodes = |nodes, placed| List.fold(nodes, [], |acc, item| insert_ring_node(acc, item, placed, 0, List.len(acc), []))

insert_ring_node : List(BfsNode), BfsNode, List(FrameNode), U64, U64, List(BfsNode) -> List(BfsNode)
insert_ring_node = |sorted, item, placed, idx, len, acc| {
    if idx >= len {
        List.append(acc, item)
    } else {
        match List.get(sorted, idx) {
            Err(_) => List.append(acc, item)
            Ok(cur) => {
                ia = parent_angle_of(placed, item.parent_id)
                ca = parent_angle_of(placed, cur.parent_id)
                comes_before = if ia != ca { ia < ca } else { str_lt(item.id, cur.id) }
                if comes_before {
                    rest = List.sublist(sorted, { start: idx, len: len - idx })
                    List.concat(List.append(acc, item), rest)
                } else {
                    insert_ring_node(sorted, item, placed, idx + 1, len, List.append(acc, cur))
                }
            }
        }
    }
}

# --- §6 Plain-Text List/Tree Floor Renderer --------------------------------

render_tree_floor : Str, List(FrameNode), List(FrameEdge) -> Str
render_tree_floor = |focus_id, nodes, edges| {
    root_lines = match find_frame_node(nodes, focus_id) {
        Err(_) => ["[0] ${focus_id}"]
        Ok(root) => {
            badge_s = if List.is_empty(root.badges) { "" } else { " [${Str.join_with(root.badges, ",")}]" }
            header = "[0] ${root.id}: ${root.label}${badge_s} (ring=0 angle=0)"
            child_lines = render_tree_children(root.id, 1, nodes, edges)
            more_line = if root.more > 0 { ["  ... (+${U64.to_str(root.more)} more)"] } else { [] }
            List.concat([header], List.concat(child_lines, more_line))
        }
    }
    non_tree = List.keep_if(edges, |e| !e.is_tree)
    also_lines = if List.is_empty(non_tree) {
        []
    } else {
        entries = List.map(non_tree, |e| "  ${e.source} -> ${e.verb}: ${e.target} (${e.id})")
        List.concat(["also linked:"], entries)
    }
    Line.format_lines(List.concat(root_lines, also_lines))
}

render_tree_children : Str, U64, List(FrameNode), List(FrameEdge) -> List(Str)
render_tree_children = |parent_id, depth, nodes, edges| {
    if depth > 5 {
        []
    } else {
        indent = Str.join_with(List.repeat("  ", depth), "")
        children = List.keep_if(nodes, |n| n.hop > 0 and n.parent_id == parent_id)
        List.fold(children, [], |acc, ch| {
            dir_verb = match find_frame_edge(edges, ch.tree_edge_id) {
                Ok(e) =>
                    if e.target == parent_id and e.source == ch.id {
                        "<- ${e.verb}:"
                    } else {
                        "-> ${e.verb}:"
                    }
                Err(_) => "-> link:"
            }
            line = "${indent}${dir_verb} ${ch.id} (${ch.label}) [ring=${U64.to_str(ch.ring)} angle=${U64.to_str(ch.angle)}]"
            more_l = if ch.more > 0 { ["${indent}  ... (+${U64.to_str(ch.more)} more)"] } else { [] }
            sub = render_tree_children(ch.id, depth + 1, nodes, edges)
            List.concat(List.append(acc, line), List.concat(sub, more_l))
        })
    }
}

# --- Semantic UI View, Layout, Stdio View ----------------------------------

view : Model -> Str
view = |model| layout(model, 120, 40)

layout : Model, U64, U64 -> Str
layout = |model, width, height| {
    node_rows = List.map(model.frame.nodes, |n| {
        Ui.row([
            Ui.data_cell(n.id),
            Ui.data_cell(n.label),
            Ui.data_cell(U64.to_str(n.ring)),
            Ui.data_cell(U64.to_str(n.angle)),
            Ui.data_cell(U64.to_str(n.more)),
            Ui.data_cell(Str.join_with(n.badges, ",")),
        ])
    })
    nodes_table = Ui.table(
        "D5 Polar Frame",
        List.concat(
            [
                Ui.row([
                    Ui.header_cell("ID"),
                    Ui.header_cell("Label"),
                    Ui.header_cell("Ring"),
                    Ui.header_cell("Angle"),
                    Ui.header_cell("More"),
                    Ui.header_cell("Badges"),
                ]),
            ],
            node_rows,
        ),
    )
    floor_panel = Ui.panel("List/Tree Floor", [Ui.text(model.frame.tree_floor)])
    status = Ui.status_bar_text(
        "Graph Explorer",
        "viewer=${model.viewer} focus=${model.focus} radius=${U64.to_str(model.radius)} budget=${U64.to_str(model.budget)} nodes=${U64.to_str(List.len(model.frame.nodes))} vp=${U64.to_str(width)}x${U64.to_str(height)} | ${model.last_reply}",
    )
    doc = Ui.doc(
        "Graph Explorer (D5)",
        Ui.document([
            Ui.page("Graph Explorer", [
                Ui.heading(1, "D5 Polar Graph Explorer"),
                Ui.panel("Nodes", [nodes_table]),
                floor_panel,
                status,
            ]),
        ]),
        [
            Ui.action("render", "render", "Render Tree Floor"),
            Ui.action("back", "back", "Back"),
            Ui.action("zoom_in", "zoom 1", "Zoom In"),
            Ui.action("zoom_out", "zoom 3", "Zoom Out"),
        ],
    )
    Ui.render_json(doc)
}

stdio_view : Model -> Str
stdio_view = |model| Line.format_lines(model.stdio_lines)

# --- Records, Snapshot, Restore (RocJson.encode) ---------------------------

encode_frame_json : Frame -> RocJson
encode_frame_json = |f| {
    if !f.ok {
        RocJson.Object([
            { key: "ok", value: RocJson.Bool(Bool.False) },
            { key: "error", value: RocJson.String(f.error) },
        ])
    } else {
        nodes_j = List.map(f.nodes, |n| {
            RocJson.Object([
                { key: "id", value: RocJson.String(n.id) },
                { key: "head_id", value: RocJson.String(n.head_id) },
                { key: "kind", value: RocJson.String(n.kind) },
                { key: "label", value: RocJson.String(n.label) },
                { key: "hop", value: RocJson.Number(U64.to_str(n.hop)) },
                { key: "ring", value: RocJson.Number(U64.to_str(n.ring)) },
                { key: "angle", value: RocJson.Number(U64.to_str(n.angle)) },
                { key: "more", value: RocJson.Number(U64.to_str(n.more)) },
                { key: "badges", value: RocJson.Array(List.map(n.badges, |b| RocJson.String(b))) },
            ])
        })
        edges_j = List.map(f.edges, |e| {
            RocJson.Object([
                { key: "id", value: RocJson.String(e.id) },
                { key: "verb", value: RocJson.String(e.verb) },
                { key: "source", value: RocJson.String(e.source) },
                { key: "target", value: RocJson.String(e.target) },
                { key: "is_tree", value: RocJson.Bool(e.is_tree) },
            ])
        })
        RocJson.Object([
            { key: "ok", value: RocJson.Bool(Bool.True) },
            { key: "viewer", value: RocJson.String(f.viewer) },
            { key: "focus", value: RocJson.String(f.focus) },
            { key: "radius", value: RocJson.Number(U64.to_str(f.radius)) },
            { key: "budget", value: RocJson.Number(U64.to_str(f.budget)) },
            { key: "claims_untrusted", value: RocJson.Bool(f.claims_untrusted) },
            {
                key: "cuts",
                value: RocJson.Object([
                    { key: "budget", value: RocJson.Bool(f.cuts_budget) },
                    { key: "radius", value: RocJson.Bool(f.cuts_radius) },
                ]),
            },
            { key: "ignored_supersedes", value: RocJson.Array(List.map(f.ignored_supersedes, |s| RocJson.String(s))) },
            { key: "skipped_unknown_verbs", value: RocJson.Number(U64.to_str(f.skipped_unknown_verbs)) },
            { key: "nodes", value: RocJson.Array(nodes_j) },
            { key: "edges", value: RocJson.Array(edges_j) },
            { key: "tree_floor", value: RocJson.String(f.tree_floor) },
        ])
    }
}

records : Model -> Str
records = |model| {
    encode_json_safe(
        RocJson.Object([
            { key: "app_id", value: RocJson.String("graph-explorer") },
            { key: "purity", value: RocJson.String("pure") },
            { key: "viewer", value: RocJson.String(model.viewer) },
            { key: "focus", value: RocJson.String(model.focus) },
            { key: "radius", value: RocJson.Number(U64.to_str(model.radius)) },
            { key: "budget", value: RocJson.Number(U64.to_str(model.budget)) },
            { key: "verb_filter", value: RocJson.String(model.verb_filter) },
            { key: "since", value: RocJson.String(model.since) },
            { key: "history", value: RocJson.Array(List.map(model.history, |h| RocJson.String(h))) },
            { key: "frame", value: encode_frame_json(model.frame) },
            {
                key: "last_intent",
                value: RocJson.Object([
                    { key: "intent", value: RocJson.String(model.last_intent.intent) },
                    { key: "target_id", value: RocJson.String(model.last_intent.target_id) },
                    { key: "ok", value: RocJson.Bool(model.last_intent.ok) },
                    { key: "error", value: RocJson.String(model.last_intent.error) },
                    { key: "frame_changes", value: RocJson.Bool(model.last_intent.frame_changes) },
                    { key: "claim_untrusted", value: RocJson.Bool(model.last_intent.claim_untrusted) },
                    { key: "uri_shape", value: RocJson.String(model.last_intent.uri_shape) },
                ]),
            },
            { key: "last_error", value: RocJson.String(model.last_error) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
            { key: "last_reply", value: RocJson.String(model.last_reply) },
        ]),
    )
}

snapshot : Model -> Str
snapshot = |model| {
    encode_json_safe(
        RocJson.Object([
            { key: "v", value: RocJson.String("GE1") },
            { key: "viewer", value: RocJson.String(model.viewer) },
            { key: "focus", value: RocJson.String(model.focus) },
            { key: "radius", value: RocJson.Number(U64.to_str(model.radius)) },
            { key: "budget", value: RocJson.Number(U64.to_str(model.budget)) },
            { key: "verb_filter", value: RocJson.String(model.verb_filter) },
            { key: "since", value: RocJson.String(model.since) },
            { key: "history", value: RocJson.Array(List.map(model.history, |h| RocJson.String(h))) },
            { key: "li_intent", value: RocJson.String(model.last_intent.intent) },
            { key: "li_target", value: RocJson.String(model.last_intent.target_id) },
            { key: "li_ok", value: RocJson.Bool(model.last_intent.ok) },
            { key: "li_error", value: RocJson.String(model.last_intent.error) },
            { key: "li_fc", value: RocJson.Bool(model.last_intent.frame_changes) },
            { key: "li_cu", value: RocJson.Bool(model.last_intent.claim_untrusted) },
            { key: "li_uri", value: RocJson.String(model.last_intent.uri_shape) },
            { key: "last_error", value: RocJson.String(model.last_error) },
            { key: "steps", value: RocJson.Number(U64.to_str(model.steps)) },
            { key: "last_reply", value: RocJson.String(model.last_reply) },
            { key: "stdio_lines", value: RocJson.Array(List.map(model.stdio_lines, |s| RocJson.String(s))) },
        ]),
    )
}

restore : Str -> Model
restore = |raw| {
    match RocJson.decode(raw) {
        Err(_) => init(0)
        Ok(doc) =>
            if json_str_or(doc, "v", "") != "GE1" {
                init(0)
            } else {
                viewer = json_str_or(doc, "viewer", "bob")
                focus = json_str_or(doc, "focus", "obj-root")
                r_raw = json_u64_or(doc, "radius", 2)
                radius = if r_raw >= 1 and r_raw <= 4 { r_raw } else { 2 }
                b_raw = json_u64_or(doc, "budget", 50)
                budget = if b_raw >= 1 and b_raw <= 2000 { b_raw } else { 50 }
                vf = json_str_or(doc, "verb_filter", "")
                since = json_str_or(doc, "since", "")
                hist = List.fold(json_arr_or(doc, "history"), [], |acc, it| match RocJson.as_string(it) {
                    Ok(s) => List.append(acc, s)
                    Err(_) => acc
                })
                f = build_d5_frame(default_objects, default_links, viewer, focus, radius, budget, vf, since)
                reply = json_str_or(doc, "last_reply", "RESTORED")
                lines = List.map(json_arr_or(doc, "stdio_lines"), |it| match RocJson.as_string(it) {
                    Ok(s) => s
                    Err(_) => ""
                })
                {
                    viewer: viewer,
                    focus: focus,
                    radius: radius,
                    budget: budget,
                    verb_filter: vf,
                    since: since,
                    history: hist,
                    frame: f,
                    last_intent: {
                        intent: json_str_or(doc, "li_intent", ""),
                        target_id: json_str_or(doc, "li_target", ""),
                        ok: json_bool_or(doc, "li_ok", Bool.True),
                        error: json_str_or(doc, "li_error", ""),
                        frame_changes: json_bool_or(doc, "li_fc", Bool.False),
                        claim_untrusted: json_bool_or(doc, "li_cu", Bool.False),
                        uri_shape: json_str_or(doc, "li_uri", ""),
                    },
                    last_error: json_str_or(doc, "last_error", ""),
                    steps: json_u64_or(doc, "steps", 0),
                    last_reply: reply,
                    stdio_lines: if List.is_empty(lines) { split_lines_str(f.tree_floor) } else { lines },
                }
            }
    }
}

# --- Deterministic Sorting & Lookup Helpers --------------------------------

find_obj : List(GraphObj), Str -> Try(GraphObj, [NotFound])
find_obj = |objs, id| match List.find_first(objs, |o| o.id == id) {
    Ok(o) => Ok(o)
    Err(_) => Err(NotFound)
}

obj_author : List(GraphObj), Str -> Str
obj_author = |objs, id| match find_obj(objs, id) {
    Ok(o) => o.author
    Err(_) => ""
}

find_frame_node : List(FrameNode), Str -> Try(FrameNode, [NotFound])
find_frame_node = |nodes, id| match List.find_first(nodes, |n| n.id == id) {
    Ok(n) => Ok(n)
    Err(_) => Err(NotFound)
}

find_frame_edge : List(FrameEdge), Str -> Try(FrameEdge, [NotFound])
find_frame_edge = |edges, id| match List.find_first(edges, |e| e.id == id) {
    Ok(e) => Ok(e)
    Err(_) => Err(NotFound)
}

sort_objs : List(GraphObj) -> List(GraphObj)
sort_objs = |xs| List.fold(xs, [], |acc, item| insert_obj(acc, item, 0, List.len(acc), []))

insert_obj : List(GraphObj), GraphObj, U64, U64, List(GraphObj) -> List(GraphObj)
insert_obj = |sorted, item, idx, len, acc| {
    if idx >= len {
        List.append(acc, item)
    } else {
        match List.get(sorted, idx) {
            Err(_) => List.append(acc, item)
            Ok(cur) =>
                if str_lt(item.id, cur.id) {
                    List.concat(List.append(acc, item), List.sublist(sorted, { start: idx, len: len - idx }))
                } else {
                    insert_obj(sorted, item, idx + 1, len, List.append(acc, cur))
                }
        }
    }
}

sort_links : List(GraphLink) -> List(GraphLink)
sort_links = |xs| List.fold(xs, [], |acc, item| insert_link(acc, item, 0, List.len(acc), []))

insert_link : List(GraphLink), GraphLink, U64, U64, List(GraphLink) -> List(GraphLink)
insert_link = |sorted, item, idx, len, acc| {
    if idx >= len {
        List.append(acc, item)
    } else {
        match List.get(sorted, idx) {
            Err(_) => List.append(acc, item)
            Ok(cur) =>
                if str_lt(item.id, cur.id) {
                    List.concat(List.append(acc, item), List.sublist(sorted, { start: idx, len: len - idx }))
                } else {
                    insert_link(sorted, item, idx + 1, len, List.append(acc, cur))
                }
        }
    }
}

sort_neighbors : List(NeighborEdge) -> List(NeighborEdge)
sort_neighbors = |xs| List.fold(xs, [], |acc, item| insert_nbr(acc, item, 0, List.len(acc), []))

insert_nbr : List(NeighborEdge), NeighborEdge, U64, U64, List(NeighborEdge) -> List(NeighborEdge)
insert_nbr = |sorted, item, idx, len, acc| {
    if idx >= len {
        List.append(acc, item)
    } else {
        match List.get(sorted, idx) {
            Err(_) => List.append(acc, item)
            Ok(cur) => {
                less = if item.neighbor_id != cur.neighbor_id {
                    str_lt(item.neighbor_id, cur.neighbor_id)
                } else {
                    str_lt(item.edge_id, cur.edge_id)
                }
                if less {
                    List.concat(List.append(acc, item), List.sublist(sorted, { start: idx, len: len - idx }))
                } else {
                    insert_nbr(sorted, item, idx + 1, len, List.append(acc, cur))
                }
            }
        }
    }
}

str_lt : Str, Str -> Bool
str_lt = |a, b| bytes_lt(Str.to_utf8(a), Str.to_utf8(b), 0)

bytes_lt : List(U8), List(U8), U64 -> Bool
bytes_lt = |a, b, idx| {
    la = List.len(a)
    lb = List.len(b)
    if idx >= la and idx >= lb {
        Bool.False
    } else if idx >= la {
        Bool.True
    } else if idx >= lb {
        Bool.False
    } else {
        ba = byte_at(a, idx)
        bb = byte_at(b, idx)
        if ba != bb { ba < bb } else { bytes_lt(a, b, idx + 1) }
    }
}

# --- Wasm32-Safe Helpers ---------------------------------------------------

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
        Ok(s) => match U64.from_str(s) {
            Ok(n) => n
            Err(_) => fallback
        }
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

json_arr_or : RocJson, Str -> List(RocJson)
json_arr_or = |obj, key| match RocJson.get(obj, key) {
    Ok(v) => match RocJson.as_array(v) {
        Ok(xs) => xs
        Err(_) => []
    }
    Err(_) => []
}

parse_u64_strict : Str -> Try(U64, [BadU64])
parse_u64_strict = |s| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    if len == 0 {
        Err(BadU64)
    } else {
        parse_u64_bytes(bytes, 0, len, 0)
    }
}

parse_u64_bytes : List(U8), U64, U64, U64 -> Try(U64, [BadU64])
parse_u64_bytes = |bytes, idx, len, acc| {
    if idx >= len {
        Ok(acc)
    } else {
        b = byte_at(bytes, idx)
        if b >= 48 and b <= 57 {
            parse_u64_bytes(bytes, idx + 1, len, acc * 10 + (b - 48).to_u64())
        } else {
            Err(BadU64)
        }
    }
}

bool_to_str : Bool -> Str
bool_to_str = |b| if b { "true" } else { "false" }

add_unique_str : List(Str), Str -> List(Str)
add_unique_str = |xs, s| if List.any(xs, |x| x == s) { xs } else { List.append(xs, s) }

split_lines_str : Str -> List(Str)
split_lines_str = |s| List.map(Line.split_newlines_bytes(Str.to_utf8(s)), bytes_to_str)

split_first_word : Str -> { first : Str, rest : Str }
split_first_word = |s| {
    bytes = Str.to_utf8(s)
    len = List.len(bytes)
    i0 = skip_sp(bytes, 0, len)
    i1 = skip_non_sp(bytes, i0, len)
    first = if i1 > i0 { bytes_to_str(List.sublist(bytes, { start: i0, len: i1 - i0 })) } else { "" }
    i2 = skip_sp(bytes, i1, len)
    rest = if i2 < len { bytes_to_str(List.sublist(bytes, { start: i2, len: len - i2 })) } else { "" }
    { first: first, rest: rest }
}

skip_sp : List(U8), U64, U64 -> U64
skip_sp = |bytes, idx, len|
    if idx >= len { len } else if byte_at(bytes, idx) == 32 or byte_at(bytes, idx) == 9 { skip_sp(bytes, idx + 1, len) } else { idx }

skip_non_sp : List(U8), U64, U64 -> U64
skip_non_sp = |bytes, idx, len|
    if idx >= len { len } else if byte_at(bytes, idx) != 32 and byte_at(bytes, idx) != 9 { skip_non_sp(bytes, idx + 1, len) } else { idx }

lower_byte : U8 -> U8
lower_byte = |b| if b >= 65 and b <= 90 { b + 32 } else { b }

lower_ascii : Str -> Str
lower_ascii = |s| bytes_to_str(List.map(Str.to_utf8(s), lower_byte))

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| List.get(bytes, idx) ?? 0

bytes_to_str : List(U8) -> Str
bytes_to_str = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

# --- Unit Expect Tests -----------------------------------------------------

has_ring_angle_collision : List(FrameNode) -> Bool
has_ring_angle_collision = |nodes| check_coll_outer(nodes, 0, List.len(nodes))

check_coll_outer : List(FrameNode), U64, U64 -> Bool
check_coll_outer = |nodes, i, len| {
    if i >= len {
        Bool.False
    } else if check_coll_inner(nodes, i, i + 1, len) {
        Bool.True
    } else {
        check_coll_outer(nodes, i + 1, len)
    }
}

check_coll_inner : List(FrameNode), U64, U64, U64 -> Bool
check_coll_inner = |nodes, i, j, len| {
    if j >= len {
        Bool.False
    } else {
        ni = List.get(nodes, i)
        nj = List.get(nodes, j)
        coll = match ni {
            Ok(a) => match nj {
                Ok(b) => a.ring == b.ring and a.angle == b.angle
                Err(_) => Bool.False
            }
            Err(_) => Bool.False
        }
        if coll { Bool.True } else { check_coll_inner(nodes, i, j + 1, len) }
    }
}

expect {
    # D5 polar layout: 0..65535 angles, ring == hop, focus at (0,0), zero collisions, private omitted, edited badge
    m0 = init(0)
    f = m0.frame
    all_valid_angles = List.all(f.nodes, |n| n.angle <= 65535 and n.ring == n.hop)
    no_private = !List.any(f.nodes, |n| n.id == "obj-private")
    focus_ok = match find_frame_node(f.nodes, "obj-root") {
        Ok(root) => root.ring == 0 and root.angle == 0 and root.more == 0 and List.any(root.badges, |b| b == "edited")
        Err(_) => Bool.False
    }
    f.ok
        and all_valid_angles
        and !has_ring_angle_collision(f.nodes)
        and no_private
        and focus_ok
        and f.cuts_radius
        and !f.cuts_budget
        and !f.claims_untrusted
}

expect {
    # No existence oracle: private focus vs nonexistent focus MUST return byte-identical focus_unavailable
    f_priv = build_d5_frame(default_objects, default_links, "bob", "obj-private", 2, 50, "", "")
    f_miss = build_d5_frame(default_objects, default_links, "bob", "obj-does-not-exist-999", 2, 50, "", "")
    j_priv = encode_json_safe(encode_frame_json(f_priv))
    j_miss = encode_json_safe(encode_frame_json(f_miss))
    m_priv = update(init(0), 1, "focus obj-private")
    m_miss = update(init(0), 1, "focus obj-does-not-exist-999")
    !f_priv.ok
        and f_priv.error == "focus_unavailable"
        and j_priv == j_miss
        and m_priv.last_reply == m_miss.last_reply
        and records(m_priv) == records(m_miss)
}

rev_list = |xs| List.fold(xs, [], |acc, x| List.concat([x], acc))

expect {
    # Permutation invariance: reversed input objects and links yield byte-identical polar frame
    f1 = build_d5_frame(default_objects, default_links, "bob", "obj-root", 2, 50, "", "")
    f2 = build_d5_frame(rev_list(default_objects), rev_list(default_links), "bob", "obj-root", 2, 50, "", "")
    encode_json_safe(encode_frame_json(f1)) == encode_json_safe(encode_frame_json(f2))
}

expect {
    # ignored_supersedes, skipped_unknown_verbs, claims_untrusted on time filter, and parameter validation
    m0 = init(0)
    m_since = update(m0, 1, "since 2026-11-01T00:00:00Z")
    m_bad_r = update(m0, 1, "zoom 5")
    m_bad_b = update(m0, 1, "budget 0")
    m_bad_v = update(m0, 1, "filter supersede")
    List.any(m_since.frame.ignored_supersedes, |id| id == "lnk-sup-bad")
        and m_since.frame.skipped_unknown_verbs >= 1
        and m_since.frame.claims_untrusted
        and m_bad_r.last_error == "radius_out_of_range"
        and m_bad_b.last_error == "budget_out_of_range"
        and m_bad_v.last_error == "verb_not_drawable"
}

expect {
    # All 5 canonical intents: frame_changes is true ONLY on focus; history back works
    m0 = init(0)
    m1 = update(m0, 1, "intent identify obj-root")
    m2 = update(m1, 1, "intent identify-link lnk-reply-1")
    m3 = update(m2, 1, "intent open obj-root")
    m4 = update(m3, 1, "intent inspect-link lnk-reply-1")
    m5 = update(m4, 1, "intent focus obj-reply-1")
    m6 = update(m5, 1, "back")
    !m1.last_intent.frame_changes
        and m1.last_intent.claim_untrusted
        and !m2.last_intent.frame_changes
        and !m3.last_intent.frame_changes
        and m3.last_intent.uri_shape == "head"
        and !m4.last_intent.frame_changes
        and m4.last_intent.uri_shape == "obj"
        and m5.last_intent.frame_changes
        and m5.focus == "obj-reply-1"
        and m6.focus == "obj-root"
}

expect {
    # §6 plain-text List/Tree floor markers and escape-free stdio_view
    m0 = init(0)
    floor = stdio_view(m0)
    Str.contains(floor, "<- reply:")
        and Str.contains(floor, "-> quote:")
        and Str.contains(floor, "also linked:")
        and !Line.has_escape(floor)
}

expect {
    # Snapshot / restore round-trip and garbage totality + Semantic JSON + wants == "{}"
    m0 = init(0)
    m1 = update(m0, 1, "focus obj-reply-1")
    m2 = update(m1, 1, "zoom 3")
    s1 = snapshot(m2)
    r1 = restore(s1)
    bad = restore("<<<not-json>>>")
    v = view(r1)
    snapshot(r1) == s1
        and records(r1) == records(m2)
        and view(r1) == view(m2)
        and bad.focus == "obj-root"
        and bad.steps == 0
        and Str.contains(v, "\"kind\":\"semantic\"")
        and wants(m2) == "{}"
}
