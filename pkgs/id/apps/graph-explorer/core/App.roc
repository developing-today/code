import primitives.Primitives
import transclude.Transclude
import lib.RocNum
import lib.Line
import lib.RocJson
import lib.Ui
import lib.RocText

## Vault-style D5 Polar Radial Graph Explorer.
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
## - Arcade challenge (`challenge`): five escalating rounds derived only from
##   the visible (read-authority-filtered) frame, `answer <n>` or a bare
##   number, hints for 30 points, 3 lives with 3 tries per round, streak
##   bonuses, win/lose grades, and `next` for a harder run banking the score.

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

Challenge : {
    phase : Str,
    level : U64,
    round : U64,
    lives : U64,
    tries : U64,
    score : U64,
    banked : U64,
    streak : U64,
    best_streak : U64,
    goal : U64,
    answer : U64,
    question : Str,
    hint_text : Str,
    hints_used : U64,
    correct : U64,
    penalty : U64,
    hint_round : U64,
    attempts : U64,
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
    challenge : Challenge,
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
        challenge: idle_challenge,
    }
}

wants : Model -> Str
wants = |_model| "{}"

# --- Command Dispatch (WASM + stdio) ---------------------------------------

update : Model, U64, Str -> Model
update = |model, _pid, raw_ev| {
    clean = Line.format_line(raw_ev)
    if clean == "" {
        refuse_usage(model, "empty_command", "ERR: empty_command - type help for commands.")
    } else {
        split0 = split_first_word(clean)
        cmd = canonical_cmd(lower_ascii(split0.first))
        match cmd {
            "" => refuse_usage(model, "empty_command", "ERR: empty_command - type help for commands.")
            "render" => if split0.rest != "" {
                refuse_usage(model, "unexpected_argument", "ERR: unexpected_argument - usage: render")
            } else {
                lines = reply_lines(model, if model.frame.ok {
                    split_lines_str(model.frame.tree_floor)
                } else {
                    ["ERR: ${model.frame.error} - render shows the visible frame; fix viewer/focus/filter first."]
                })
                {
                    ..model,
                    steps: model.steps + 1,
                    last_reply: "RENDER nodes=${U64.to_str(List.len(model.frame.nodes))} edges=${U64.to_str(List.len(model.frame.edges))}",
                    stdio_lines: lines,
                }
            }
            "intent" => {
                split1 = split_first_word(split0.rest)
                intent_name = lower_ascii(split1.first)
                if intent_name == "" {
                    refuse_usage(model, "missing_argument", "ERR: missing_argument - usage: intent <identify|identify-link|open|inspect-link|focus> <id>")
                } else if model.challenge.phase == "playing" and intent_name == "focus" {
                    challenge_locked(model)
                } else {
                    apply_intent_arg(model, intent_name, split1.rest)
                }
            }
            "identify" => apply_intent_arg(model, "identify", split0.rest)
            "identify-link" => apply_intent_arg(model, "identify-link", split0.rest)
            "open" => apply_intent_arg(model, "open", split0.rest)
            "inspect-link" => apply_intent_arg(model, "inspect-link", split0.rest)
            "focus" =>
                if model.challenge.phase == "playing" {
                    challenge_locked(model)
                } else {
                    apply_intent_arg(model, "focus", split0.rest)
                }
            "back" => if model.challenge.phase == "playing" { challenge_locked(model) } else { no_arg_cmd(model, split0.rest, "back", apply_back) }
            "zoom" => if model.challenge.phase == "playing" { challenge_locked(model) } else { one_arg_cmd(model, split0.rest, "zoom <1..4>", apply_zoom) }
            "budget" => if model.challenge.phase == "playing" { challenge_locked(model) } else { one_arg_cmd(model, split0.rest, "budget <1..2000>", apply_budget) }
            "expand" => if model.challenge.phase == "playing" { challenge_locked(model) } else { one_arg_cmd(model, split0.rest, "expand [id]", apply_expand) }
            "filter" => if model.challenge.phase == "playing" { challenge_locked(model) } else { one_arg_cmd(model, split0.rest, "filter [verb|all]", apply_filter) }
            "viewer" => if model.challenge.phase == "playing" { challenge_locked(model) } else { one_arg_cmd(model, split0.rest, "viewer [name]", apply_viewer) }
            "since" => if model.challenge.phase == "playing" { challenge_locked(model) } else { one_arg_cmd(model, split0.rest, "since [iso|none]", apply_since) }
            "challenge" => {
                arg_word = split_first_word(split0.rest)
                apply_challenge_cmd(model, lower_ascii(arg_word.first), arg_word.rest)
            }
            "answer" => one_arg_cmd(model, split0.rest, "answer <n>", apply_answer)
            "hint" => no_arg_cmd(model, split0.rest, "hint", apply_hint)
            "next" => no_arg_cmd(model, split0.rest, "next", apply_next)
            "restart" => no_arg_cmd(model, split0.rest, "restart", apply_restart)
            "off" => no_arg_cmd(model, split0.rest, "off", |m| apply_challenge_off(m, Bool.False))
            "quit" => apply_quit(model, split0.rest)
            "help" => apply_help(model, split0.rest)
            _ =>
                if model.challenge.phase == "playing" and split0.rest == "" {
                    match parse_u64_strict(cmd) {
                        Ok(n) => apply_answer_value(model, n)
                        Err(_) => refuse_usage(model, "unknown_command", "ERR: unknown_command - type help; while playing answer with answer <n> or a bare number.")
                    }
                } else {
                    refuse_usage(model, "unknown_command", "ERR: unknown_command - bare numbers only answer during a challenge; type challenge to play or help for commands.")
                }
        }
    }
}

# Every refusal answers with a notice plus the declared button row (and the
# HUD/question while playing); nothing is silently ignored.
refuse_usage : Model, Str, Str -> Model
refuse_usage = |model, error, msg| {
    ch = model.challenge
    if ch.phase == "playing" {
        challenge_reply(model, ch, error, challenge_playing_lines(ch, [msg]))
    } else {
        challenge_reply(model, ch, error, [msg, challenge_buttons(ch)])
    }
}

# Canonical aliases: every alias drives exactly the same command as its
# canonical form (play=start challenge, guess=answer, reset=restart,
# continue=next, stop=off, h/?=help, q/exit=quit).
canonical_cmd : Str -> Str
canonical_cmd = |c|
    match c {
        "play" => "challenge"
        "start" => "challenge"
        "guess" => "answer"
        "reset" => "restart"
        "again" => "restart"
        "retry" => "restart"
        "continue" => "next"
        "stop" => "off"
        "h" => "help"
        "?" => "help"
        "q" => "quit"
        "exit" => "quit"
        _ => c
    }

apply_quit : Model, Str -> Model
apply_quit = |model, rest|
    if rest != "" {
        refuse_usage(model, "unexpected_argument", "ERR: unexpected_argument - usage: quit")
    } else if model.challenge.phase != "off" {
        apply_challenge_off(model, Bool.True)
    } else {
        { ..model, steps: model.steps + 1, last_reply: "BYE", stdio_lines: ["BYE"] }
    }

apply_help : Model, Str -> Model
apply_help = |model, rest|
    if rest != "" {
        refuse_usage(model, "unexpected_argument", "ERR: unexpected_argument - usage: help")
    } else {
        msg = "COMMANDS: render | intent <identify|identify-link|open|inspect-link|focus> <id> | back | zoom <1..4> | budget <1..2000> | expand [id] | filter [verb|all] | viewer [name] | since [iso|none] | challenge | answer <n> (or bare number) | hint | next | restart | off | quit | help | aliases: play guess reset continue stop h q"
        { ..model, steps: model.steps + 1, last_reply: msg, stdio_lines: reply_lines(model, [msg]) }
    }

no_arg_cmd : Model, Str, Str, (Model -> Model) -> Model
no_arg_cmd = |model, rest, usage, run|
    if rest != "" {
        refuse_usage(model, "unexpected_argument", "ERR: unexpected_argument - usage: ${usage}")
    } else {
        run(model)
    }

one_arg_cmd : Model, Str, Str, (Model, Str -> Model) -> Model
one_arg_cmd = |model, rest, usage, run| {
    word = split_first_word(rest)
    if word.rest != "" {
        refuse_usage(model, "unexpected_argument", "ERR: unexpected_argument - usage: ${usage}")
    } else {
        run(model, word.first)
    }
}

apply_intent_arg : Model, Str, Str -> Model
apply_intent_arg = |model, intent_name, rest| {
    word = split_first_word(rest)
    if word.rest != "" {
        refuse_usage(model, "unexpected_argument", "ERR: unexpected_argument - usage: intent <identify|identify-link|open|inspect-link|focus> <id>")
    } else {
        apply_intent(model, intent_name, word.first)
    }
}

apply_intent : Model, Str, Str -> Model
apply_intent = |model, intent_name, raw_target| {
    target_id = lower_ascii(raw_target)
    if target_id == "" {
        refuse_usage(model, "missing_argument", "ERR: missing_argument - usage: intent <identify|identify-link|open|inspect-link|focus> <id>")
    } else {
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
                    { ..model, last_intent: res, last_error: "", steps: model.steps + 1, last_reply: reply, stdio_lines: reply_lines(model, [reply]) }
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
                    { ..model, last_intent: res, last_error: "", steps: model.steps + 1, last_reply: reply, stdio_lines: reply_lines(model, [reply]) }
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
                    { ..model, last_intent: res, last_error: "", steps: model.steps + 1, last_reply: reply, stdio_lines: reply_lines(model, [reply]) }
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
                    { ..model, last_intent: res, last_error: "", steps: model.steps + 1, last_reply: reply, stdio_lines: reply_lines(model, [reply]) }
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
                msg = "ERR: ${next_frame.error} - that node is not visible to this viewer; render to see visible nodes."
                {
                    ..model,
                    last_intent: res,
                    last_error: next_frame.error,
                    steps: model.steps + 1,
                    last_reply: msg,
                    stdio_lines: reply_lines(model, [msg]),
                }
            } else {
                next_hist = if next_frame.focus != model.focus {
                    push_history(model.history, model.focus)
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
                    stdio_lines: reply_lines(model, split_lines_str(next_frame.tree_floor)),
                }
            }
        }
        _ => refuse_usage(model, "unknown_intent", "ERR: unknown_intent - use identify, identify-link, open, inspect-link, or focus with an id.")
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
    msg = "ERR: target_unavailable - that target is not in the visible frame; render to see visible ids."
    { ..model, last_intent: res, last_error: "target_unavailable", steps: model.steps + 1, last_reply: msg, stdio_lines: reply_lines(model, [msg]) }
}

push_history : List(Str), Str -> List(Str)
push_history = |hist, id|
    if List.len(hist) >= 50 {
        List.append(List.sublist(hist, { start: 1, len: 49 }), id)
    } else {
        List.append(hist, id)
    }

apply_back : Model -> Model
apply_back = |model| {
    hlen = List.len(model.history)
    if hlen == 0 {
        msg = "BACK empty - no earlier focus in history."
        { ..model, last_error: "", steps: model.steps + 1, last_reply: msg, stdio_lines: reply_lines(model, [msg]) }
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
            stdio_lines: reply_lines(model, split_lines_str(next_frame.tree_floor)),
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
                stdio_lines: reply_lines(model, split_lines_str(next_frame.tree_floor)),
            }
        }
        _ => {
            msg = "ERR: radius_out_of_range - usage: zoom <1..4>"
            { ..model, last_error: "radius_out_of_range", steps: model.steps + 1, last_reply: msg, stdio_lines: reply_lines(model, [msg]) }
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
                stdio_lines: reply_lines(model, split_lines_str(next_frame.tree_floor)),
            }
        }
        _ => {
            msg = "ERR: budget_out_of_range - usage: budget <1..2000>"
            { ..model, last_error: "budget_out_of_range", steps: model.steps + 1, last_reply: msg, stdio_lines: reply_lines(model, [msg]) }
        }
    }
}

apply_expand : Model, Str -> Model
apply_expand = |model, target_id| {
    next_r = if model.radius < 4 { model.radius + 1 } else { 4 }
    next_focus = if target_id == "" { model.focus } else { lower_ascii(target_id) }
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
        msg = "ERR: ${next_frame.error} - that node is not visible to this viewer; render to see visible nodes."
        { ..model, last_error: next_frame.error, steps: model.steps + 1, last_reply: msg, stdio_lines: reply_lines(model, [msg]) }
    } else {
        next_hist = if next_frame.focus != model.focus { push_history(model.history, model.focus) } else { model.history }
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
            stdio_lines: reply_lines(model, split_lines_str(next_frame.tree_floor)),
        }
    }
}

apply_filter : Model, Str -> Model
apply_filter = |model, raw_verb| {
    v = lower_ascii(raw_verb)
    if v == "supersede" {
        msg = "ERR: verb_not_drawable - supersede is not drawable; use filter all or a drawable verb."
        { ..model, last_error: "verb_not_drawable", steps: model.steps + 1, last_reply: msg, stdio_lines: reply_lines(model, [msg]) }
    } else if !(v == "" or v == "all" or v == "none" or is_drawable_verb(v)) {
        refuse_usage(model, "unknown_verb", "ERR: unknown_verb - use filter all or one of reply, quote, embed, cite, mention, link, tag.")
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
            stdio_lines: reply_lines(model, split_lines_str(next_frame.tree_floor)),
        }
    }
}

apply_viewer : Model, Str -> Model
apply_viewer = |model, raw_v| {
    v = if raw_v == "" { "bob" } else { lower_ascii(raw_v) }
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
        msg = "ERR: ${next_frame.error} - viewer ${v} cannot see the current focus; switch back with viewer bob or focus a node that viewer can read."
        { ..model, viewer: v, frame: next_frame, last_error: next_frame.error, steps: model.steps + 1, last_reply: msg, stdio_lines: reply_lines(model, [msg]) }
    } else {
        reply = "VIEWER ${v} nodes=${U64.to_str(List.len(next_frame.nodes))}"
        {
            ..model,
            viewer: v,
            frame: next_frame,
            last_error: "",
            steps: model.steps + 1,
            last_reply: reply,
            stdio_lines: reply_lines(model, split_lines_str(next_frame.tree_floor)),
        }
    }
}

apply_since : Model, Str -> Model
apply_since = |model, raw_s| {
    low = lower_ascii(raw_s)
    if !(low == "" or low == "none" or low == "all" or is_iso_since(raw_s)) {
        refuse_usage(model, "invalid_since", "ERR: invalid_since - usage: since <YYYY-MM-DD[Thh:mm:ssZ]|none>")
    } else {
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
        stdio_lines: reply_lines(model, split_lines_str(next_frame.tree_floor)),
    }
    }
}

# --- Arcade Challenge -------------------------------------------------------
#
# Five escalating rounds per run, derived only from model.frame: the visible,
# read-authority-filtered nodes/edges the viewer can already see. Private or
# otherwise unreadable objects never enter the frame, so they can never enter
# a question, hint, HUD, or record. The stored answer lives only in the model
# and snapshot (the private save), never in view/records text. Frame-changing
# explorer commands are locked while playing so a round cannot shift under
# the player (or swap viewer mid-round); read-only commands still work.
# Scoring: round base 100/150/200/250/300 plus 50 per level above 1, plus a
# streak bonus of 25 per consecutive correct answer before this one. A hint
# costs 30 points at level 1 (+10/level, cap 90), deducted from score first
# with any remainder carried as a penalty against the next correct award.
# Lives/tries escalate down at higher levels (2 lives from level 4, 2 tries
# from level 6, 1 life from level 7); exhausting a round's tries costs a
# life and advances. Each attempt rotates the round order. Win: finish
# round 5 alive at or above the goal (600 at level 1, +100 per level).
# `next` after a win banks the score and starts the next, harder level.

challenge_rounds : U64
challenge_rounds = 5

# Escalation past the level-3 question tier: fewer lives/tries and a
# pricier hint, so higher levels are harder, not just bigger numbers.
challenge_lives_for : U64 -> U64
challenge_lives_for = |level| if level >= 7 { 1 } else if level >= 4 { 2 } else { 3 }

challenge_tries_for : U64 -> U64
challenge_tries_for = |level| if level >= 6 { 2 } else { 3 }

challenge_hint_cost_for : U64 -> U64
challenge_hint_cost_for = |level| if level >= 7 { 90 } else { 30 + RocNum.sub_floor(level, 1) * 10 }

# Round-order variant: each new attempt rotates which statistic each round
# asks, so restart/next is not a replay of a memorised sequence. Attempt 1
# (and legacy snapshots with no attempt count) keep the original order.
challenge_variant : U64 -> U64
challenge_variant = |attempts| {
    v = RocNum.sub_floor(attempts, 1)
    v - (v / 3) * 3
}

idle_challenge : Challenge
idle_challenge = {
    phase: "off",
    level: 1,
    round: 0,
    lives: 3,
    tries: 3,
    score: 0,
    banked: 0,
    streak: 0,
    best_streak: 0,
    goal: 0,
    answer: 0,
    question: "",
    hint_text: "",
    hints_used: 0,
    correct: 0,
    penalty: 0,
    hint_round: 0,
    attempts: 0,
}

challenge_goal_for : U64 -> U64
challenge_goal_for = |level| 500 + level * 100

# Pristine idle (never played, nothing banked) keeps records/snapshot
# byte-identical to the pre-challenge app: challenge fields are omitted.
challenge_pristine : Challenge -> Bool
challenge_pristine = |ch| ch.phase == "off" and ch.level == 1 and ch.banked == 0 and ch.score == 0 and ch.penalty == 0 and ch.attempts == 0

challenge_buttons : Challenge -> Str
challenge_buttons = |ch|
    if ch.phase == "playing" {
        "Buttons: [answer] [hint] [render] [restart] [help] [off] [quit]"
    } else if ch.phase == "won" {
        "Buttons: [next] [restart] [render] [help] [off] [quit]"
    } else if ch.phase == "lost" {
        "Buttons: [challenge] [restart] [render] [help] [off] [quit]"
    } else if challenge_pristine(ch) {
        "Buttons: [challenge] [render] [back] [zoom 1] [zoom 2] [zoom 3] [zoom 4] [help] [quit]"
    } else {
        "Buttons: [challenge] [restart] [render] [back] [zoom 1] [zoom 2] [zoom 3] [zoom 4] [help] [quit]"
    }

challenge_base_for : U64, U64 -> U64
challenge_base_for = |round, level| 100 + RocNum.sub_floor(round, 1) * 50 + RocNum.sub_floor(level, 1) * 50

challenge_max_from : U64, U64, U64 -> U64
challenge_max_from = |round, level, streak|
    if round > challenge_rounds {
        0
    } else {
        challenge_base_for(round, level) + streak * 25 + challenge_max_from(round + 1, level, streak + 1)
    }

# Most a player could legitimately have scored after `completed` rounds
# with `correct` of them right: the highest-base rounds, consecutive, so
# streak bonuses 0, 25, 50, ... (hints only ever lower the score).
challenge_score_cap : U64, U64, U64 -> U64
challenge_score_cap = |level, completed, correct|
    if correct == 0 or completed == 0 {
        0
    } else {
        challenge_base_sum(level, RocNum.sub_floor(completed, correct) + 1, completed) + 25 * (correct * RocNum.sub_floor(correct, 1) / 2)
    }

challenge_base_sum : U64, U64, U64 -> U64
challenge_base_sum = |level, from_round, to_round|
    if from_round > to_round {
        0
    } else {
        challenge_base_for(from_round, level) + challenge_base_sum(level, from_round + 1, to_round)
    }

# Banked only grows by banking a won run while levelling up, so at level L
# it cannot exceed perfect runs at every lower level.
challenge_banked_cap : U64 -> U64
challenge_banked_cap = |level| {
    # Closed form of sum over lower levels of (1250 + 250 * (level - 1)).
    n = RocNum.sub_floor(level, 1)
    n * 1250 + 125 * n * RocNum.sub_floor(n, 1)
}

challenge_danger : Challenge -> Str
challenge_danger = |ch|
    if ch.phase == "playing" and ch.score + RocNum.sub_floor(challenge_max_from(ch.round, ch.level, ch.streak), ch.penalty) < ch.goal {
        " DANGER: goal out of reach even with perfect answers - play for the grade, or restart/off."
    } else if ch.phase == "playing" and ch.tries == 1 and ch.lives == 1 {
        " DANGER: last try and last life - a miss ends the run!"
    } else if ch.phase == "playing" and ch.tries == 1 {
        " DANGER: last try on this round - a miss costs a life."
    } else if ch.phase == "playing" and ch.lives == 1 {
        " DANGER: one life left."
    } else {
        ""
    }

challenge_hud : Challenge -> Str
challenge_hud = |ch| {
    penalty_s = if ch.penalty > 0 { " Penalty: ${U64.to_str(ch.penalty)}" } else { "" }
    "HUD Goal: ${U64.to_str(ch.goal)} Score: ${U64.to_str(ch.score)} Banked: ${U64.to_str(ch.banked)} Level: ${U64.to_str(ch.level)} Round: ${U64.to_str(ch.round)}/${U64.to_str(challenge_rounds)} Lives: ${U64.to_str(ch.lives)} Tries: ${U64.to_str(ch.tries)} Streak: ${U64.to_str(ch.streak)} Correct: ${U64.to_str(ch.correct)}/${U64.to_str(challenge_rounds)} Hints: ${U64.to_str(ch.hints_used)}${penalty_s}${challenge_danger(ch)}"
}

challenge_question_line : Challenge -> Str
challenge_question_line = |ch| {
    hint_s = if ch.hint_round == ch.round {
        "Hint already used this round."
    } else {
        "Hint costs ${U64.to_str(challenge_hint_cost_for(ch.level))} points (once per round)."
    }
    "CHALLENGE Round ${U64.to_str(ch.round)}/${U64.to_str(challenge_rounds)} (Level ${U64.to_str(ch.level)}): ${ch.question} Answer with answer <n> or a bare number. ${hint_s}"
}

challenge_grade : Challenge -> Str
challenge_grade = |ch|
    if ch.phase == "lost" {
        if ch.score >= ch.goal / 2 { "D" } else { "F" }
    } else if ch.score >= ch.goal + 400 {
        "S"
    } else if ch.score >= ch.goal + 250 {
        "A"
    } else if ch.score >= ch.goal + 100 {
        "B"
    } else if ch.score >= ch.goal {
        "C"
    } else if ch.score >= ch.goal / 2 {
        "D"
    } else {
        "F"
    }

challenge_reply : Model, Challenge, Str, List(Str) -> Model
challenge_reply = |model, ch, error, lines| {
    ..model,
    challenge: ch,
    last_error: error,
    steps: model.steps + 1,
    last_reply: Str.join_with(lines, " | "),
    stdio_lines: lines,
}

challenge_playing_lines : Challenge, List(Str) -> List(Str)
challenge_playing_lines = |ch, head|
    List.concat(head, [challenge_hud(ch), challenge_question_line(ch), challenge_buttons(ch)])

# Every explorer reply carries the state-aware Buttons row (plus HUD and
# question while playing), so the text box / terminal always shows the
# verbatim commands that work right now.
reply_lines : Model, List(Str) -> List(Str)
reply_lines = |model, head|
    if model.challenge.phase == "playing" {
        challenge_playing_lines(model.challenge, head)
    } else {
        List.concat(head, [challenge_buttons(model.challenge)])
    }

challenge_locked : Model -> Model
challenge_locked = |model| {
    ch = model.challenge
    head = ["ERR: challenge_locked - frame-changing commands are locked during a challenge; answer, hint, or off first."]
    challenge_reply(model, ch, "challenge_locked", challenge_playing_lines(ch, head))
}

clamp_u64 : U64, U64 -> U64
clamp_u64 = |v, cap| if v > cap { cap } else { v }

# One question per round from the visible frame only. Level 2+ asks combined
# counts (and the angle sum) so a harder run is not a replay of memorised
# answers on the same frame.
challenge_question_for : Frame, U64, U64, U64 -> { question : Str, answer : U64, hint_text : Str }
challenge_question_for = |frame, level, round, variant| {
    nodes = List.len(frame.nodes)
    edges = List.len(frame.edges)
    ring1 = List.len(List.keep_if(frame.nodes, |n| n.ring == 1))
    beyond_focus = List.len(List.keep_if(frame.nodes, |n| n.ring >= 1))
    tree_edges = List.len(List.keep_if(frame.edges, |e| e.is_tree))
    non_tree = RocNum.sub_floor(edges, tree_edges)
    more_sum = List.fold(frame.nodes, 0, |acc, n| acc + n.more)
    badge_sum = List.fold(frame.nodes, 0, |acc, n| acc + List.len(n.badges))
    angle_max = List.fold(frame.nodes, 0, |acc, n| if n.angle > acc { n.angle } else { acc })
    angle_sum = List.fold(frame.nodes, 0, |acc, n| acc + n.angle)
    hard = level >= 2
    harder = level >= 3
    eff_raw = round + variant
    eff = if eff_raw > challenge_rounds { eff_raw - challenge_rounds } else { eff_raw }
    if eff == 1 {
        if harder {
            {
                question: "How many visible nodes plus visible edges plus node badges are in the frame?",
                answer: nodes + edges + badge_sum,
                hint_text: "Count node rows, then edges, then every badge shown on a node row, and add all three.",
            }
        } else if hard {
            {
                question: "How many visible nodes plus visible edges are in the frame?",
                answer: nodes + edges,
                hint_text: "Count every node row, then every edge (tree lines plus also-linked lines), and add them.",
            }
        } else {
            {
                question: "How many visible nodes are in the frame?",
                answer: nodes,
                hint_text: "Count every node row in the D5 Polar Frame, the ring 0 focus included.",
            }
        }
    } else if eff == 2 {
        if harder {
            {
                question: "How many visible nodes sit beyond the focus (ring 1 or further), plus how many sit on ring 1?",
                answer: beyond_focus + ring1,
                hint_text: "Count rows with ring at least 1, then add the rows whose ring is exactly 1.",
            }
        } else if hard {
            {
                question: "How many visible nodes sit beyond the focus (ring 1 or further)?",
                answer: beyond_focus,
                hint_text: "Count node rows whose ring is at least 1; only the focus sits on ring 0.",
            }
        } else {
            {
                question: "How many visible nodes sit on ring 1?",
                answer: ring1,
                hint_text: "Count node rows whose ring is exactly 1, one hop from the focus.",
            }
        }
    } else if eff == 3 {
        if harder {
            {
                question: "How many visible edges plus node badges plus the sum of every node's more counter?",
                answer: edges + badge_sum + more_sum,
                hint_text: "Count all edges, add every badge, then add the more column over all node rows.",
            }
        } else if hard {
            {
                question: "How many visible edges plus node badges are in the frame?",
                answer: edges + badge_sum,
                hint_text: "Count tree edges and also-linked edges, then add every badge shown on a node row.",
            }
        } else {
            {
                question: "How many visible edges are in the frame?",
                answer: edges,
                hint_text: "Count the tree edges in the List/Tree floor plus the also-linked edges.",
            }
        }
    } else if eff == 4 {
        if harder {
            {
                question: "What is the sum of every node's more counter, plus all visible edges, plus node badges?",
                answer: more_sum + edges + badge_sum,
                hint_text: "Add the more column, then count tree and also-linked edges, then add every badge.",
            }
        } else if hard {
            {
                question: "What is the sum of every node's more counter, plus the non-tree edges, plus the tree edges?",
                answer: more_sum + non_tree + tree_edges,
                hint_text: "Add the more column, then count also-linked edges, then count tree edges.",
            }
        } else {
            {
                question: "What is the sum of every node's more counter, plus the number of non-tree (also-linked) edges?",
                answer: more_sum + non_tree,
                hint_text: "Add the more column over all node rows, then add the also-linked edge count.",
            }
        }
    } else if harder {
        {
            question: "What is the sum of the polar angles of every visible node, plus the largest polar angle?",
            answer: angle_sum + angle_max,
            hint_text: "Add the angle column over all node rows, then add its biggest value once more.",
        }
    } else if hard {
        {
            question: "What is the sum of the polar angles of every visible node?",
            answer: angle_sum,
            hint_text: "Add the angle column over all node rows; the focus contributes 0.",
        }
    } else {
        {
            question: "What is the largest polar angle among the visible nodes?",
            answer: angle_max,
            hint_text: "Scan the angle column of the D5 Polar Frame for its biggest value.",
        }
    }
}

start_challenge_run : Model, U64, U64, U64, Str -> Model
start_challenge_run = |model, level, banked, penalty, head| {
    if !model.frame.ok {
        msg = "ERR: challenge_unavailable - fix the frame first (frame error: ${model.frame.error})."
        challenge_reply(model, model.challenge, "challenge_unavailable", [msg, challenge_buttons(model.challenge)])
    } else if List.len(model.frame.nodes) < 5 or List.len(model.frame.edges) < 4 {
        msg = "ERR: challenge_unavailable - frame too small for a fair run (need at least 5 visible nodes and 4 edges; zoom, expand, or filter all first)."
        challenge_reply(model, model.challenge, "challenge_unavailable", [msg, challenge_buttons(model.challenge)])
    } else {
        attempts = model.challenge.attempts + 1
        q = challenge_question_for(model.frame, level, 1, challenge_variant(attempts))
        ch = {
            phase: "playing",
            level: level,
            round: 1,
            lives: challenge_lives_for(level),
            tries: challenge_tries_for(level),
            score: 0,
            banked: banked,
            streak: 0,
            best_streak: 0,
            goal: challenge_goal_for(level),
            answer: q.answer,
            question: q.question,
            hint_text: q.hint_text,
            hints_used: 0,
            correct: 0,
            penalty: penalty,
            hint_round: 0,
            attempts: attempts,
        }
        challenge_reply(model, ch, "", challenge_playing_lines(ch, [head]))
    }
}

apply_challenge_cmd : Model, Str, Str -> Model
apply_challenge_cmd = |model, raw_arg, extra| {
    ch = model.challenge
    arg = match raw_arg {
        "start" => ""
        "play" => ""
        _ => raw_arg
    }
    if extra != "" {
        msg = "ERR: unknown_challenge_option - use challenge, challenge off, answer <n>, hint, restart, or next."
        challenge_reply(model, ch, "unknown_challenge_option", [msg, challenge_buttons(ch)])
    } else if arg == "off" or arg == "stop" {
        apply_challenge_off(model, Bool.False)
    } else if arg == "restart" or arg == "reset" {
        apply_restart(model)
    } else if arg == "next" or arg == "continue" {
        apply_next(model)
    } else if arg != "" {
        msg = "ERR: unknown_challenge_option - use challenge, challenge off, answer <n>, hint, restart, or next."
        challenge_reply(model, ch, "unknown_challenge_option", [msg, challenge_buttons(ch)])
    } else if ch.phase == "playing" {
        head = ["ERR: challenge_already_running - answer, hint, or off first."]
        challenge_reply(model, ch, "challenge_already_running", challenge_playing_lines(ch, head))
    } else {
        head = "CHALLENGE START level=${U64.to_str(ch.level)} goal=${U64.to_str(challenge_goal_for(ch.level))} lives=${U64.to_str(challenge_lives_for(ch.level))} tries=${U64.to_str(challenge_tries_for(ch.level))} - five rounds from the visible frame only; any unbanked score is forfeited."
        start_challenge_run(model, ch.level, ch.banked, ch.penalty, head)
    }
}

# Restart the current level on the current explorer setup (viewer/focus/
# radius/budget/filter/since/history all preserved); banked and any unpaid
# hint penalty carry, unbanked score is forfeited.
apply_restart : Model -> Model
apply_restart = |model| {
    ch = model.challenge
    head = "RESTART level=${U64.to_str(ch.level)} goal=${U64.to_str(challenge_goal_for(ch.level))} banked=${U64.to_str(ch.banked)} forfeited=${U64.to_str(ch.score)} - same explorer setup, fresh lives/tries."
    start_challenge_run(model, ch.level, ch.banked, ch.penalty, head)
}

apply_next : Model -> Model
apply_next = |model| {
    ch = model.challenge
    if ch.phase != "won" {
        if ch.phase == "playing" {
            head = ["ERR: next_unavailable - finish this run first."]
            challenge_reply(model, ch, "next_unavailable", challenge_playing_lines(ch, head))
        } else {
            msg = "ERR: next_unavailable - win a challenge first, then next banks the score into a harder run."
            challenge_reply(model, ch, "next_unavailable", [msg, challenge_buttons(ch)])
        }
    } else if ch.level >= 99 {
        msg = "ERR: next_unavailable - level 99 is the cap; restart, off, or quit."
        challenge_reply(model, ch, "next_unavailable", [msg, challenge_buttons(ch)])
    } else {
        banked = ch.banked + ch.score
        head = "NEXT harder run: banked=${U64.to_str(banked)} (was ${U64.to_str(ch.banked)} + ${U64.to_str(ch.score)}) level=${U64.to_str(ch.level + 1)} goal=${U64.to_str(challenge_goal_for(ch.level + 1))} lives=${U64.to_str(challenge_lives_for(ch.level + 1))} tries=${U64.to_str(challenge_tries_for(ch.level + 1))}."
        start_challenge_run(model, ch.level + 1, banked, ch.penalty, head)
    }
}

apply_challenge_off : Model, Bool -> Model
apply_challenge_off = |model, bye| {
    ch = model.challenge
    if ch.phase == "off" {
        if bye {
            { ..model, steps: model.steps + 1, last_reply: "BYE", stdio_lines: ["BYE"] }
        } else {
            msg = "ERR: no_challenge - type challenge to start."
            challenge_reply(model, ch, "no_challenge", [msg, challenge_buttons(ch)])
        }
    } else {
        off_ch = { ..idle_challenge, level: ch.level, banked: ch.banked, penalty: ch.penalty, attempts: ch.attempts }
        tail = if bye { " BYE" } else { " - explorer commands unlocked." }
        msg = "CHALLENGE OFF banked=${U64.to_str(ch.banked)} level=${U64.to_str(ch.level)} forfeited=${U64.to_str(ch.score)}${tail}"
        challenge_reply(model, off_ch, "", [msg, challenge_buttons(off_ch)])
    }
}

apply_hint : Model -> Model
apply_hint = |model| {
    ch = model.challenge
    if ch.phase != "playing" {
        msg = "ERR: no_challenge - type challenge to start."
        challenge_reply(model, ch, "no_challenge", [msg, challenge_buttons(ch)])
    } else if ch.hint_round == ch.round {
        head = ["ERR: hint_already_used - one hint per round, no charge; answer or restart/off."]
        challenge_reply(model, ch, "hint_already_used", challenge_playing_lines(ch, head))
    } else {
        cost = challenge_hint_cost_for(ch.level)
        paid = if ch.score >= cost { cost } else { ch.score }
        next_ch = {
            ..ch,
            score: ch.score - paid,
            penalty: ch.penalty + (cost - paid),
            hints_used: ch.hints_used + 1,
            hint_round: ch.round,
        }
        parity = if ch.answer - (ch.answer / 2) * 2 == 0 { "even" } else { "odd" }
        head = ["HINT (-${U64.to_str(cost)} points): ${ch.hint_text} The answer is ${parity}."]
        challenge_reply(model, next_ch, "", challenge_playing_lines(next_ch, head))
    }
}

apply_answer : Model, Str -> Model
apply_answer = |model, raw| {
    ch = model.challenge
    if ch.phase != "playing" {
        msg = "ERR: no_challenge - type challenge to start."
        challenge_reply(model, ch, "no_challenge", [msg, challenge_buttons(ch)])
    } else if raw == "" {
        head = ["ANSWER prompt: type answer <n> or a bare number; no try spent."]
        challenge_reply(model, ch, "", challenge_playing_lines(ch, head))
    } else {
        match parse_u64_strict(raw) {
            Ok(n) => apply_answer_value(model, n)
            Err(_) => {
                head = ["ERR: invalid_answer - answer with answer <n> or a bare number; no try spent."]
                challenge_reply(model, ch, "invalid_answer", challenge_playing_lines(ch, head))
            }
        }
    }
}

apply_answer_value : Model, U64 -> Model
apply_answer_value = |model, guess| {
    ch = model.challenge
    if ch.phase != "playing" {
        msg = "ERR: no_challenge - type challenge to start."
        challenge_reply(model, ch, "no_challenge", [msg, challenge_buttons(ch)])
    } else if guess == ch.answer {
        base = challenge_base_for(ch.round, ch.level)
        bonus = ch.streak * 25
        award = RocNum.sub_floor(base + bonus, ch.penalty)
        next_streak = ch.streak + 1
        next_ch = {
            ..ch,
            score: ch.score + award,
            streak: next_streak,
            best_streak: if next_streak > ch.best_streak { next_streak } else { ch.best_streak },
            correct: ch.correct + 1,
            penalty: RocNum.sub_floor(ch.penalty, base + bonus),
        }
        head = "CORRECT +${U64.to_str(award)} points (base ${U64.to_str(base)} + streak bonus ${U64.to_str(bonus)} - hint penalty ${U64.to_str(ch.penalty)}) streak=${U64.to_str(next_streak)}"
        challenge_advance(model, next_ch, head)
    } else {
        tries_left = RocNum.sub_floor(ch.tries, 1)
        if tries_left > 0 {
            next_ch = { ..ch, tries: tries_left, streak: 0 }
            head = ["WRONG tries_left=${U64.to_str(tries_left)} lives=${U64.to_str(ch.lives)} streak reset.${challenge_danger(next_ch)}"]
            challenge_reply(model, next_ch, "", challenge_playing_lines(next_ch, head))
        } else {
            lives_left = RocNum.sub_floor(ch.lives, 1)
            failed_ch = { ..ch, tries: 0, lives: lives_left, streak: 0 }
            head = "WRONG round ${U64.to_str(ch.round)} failed - a life lost, lives_left=${U64.to_str(lives_left)}."
            if lives_left == 0 {
                challenge_finish(model, failed_ch, head, Bool.False)
            } else {
                challenge_advance(model, failed_ch, head)
            }
        }
    }
}

# Move to the next round, or finish after round 5 (win needs the goal too).
challenge_advance : Model, Challenge, Str -> Model
challenge_advance = |model, ch, head| {
    if ch.round >= challenge_rounds {
        challenge_finish(model, ch, head, ch.score >= ch.goal and ch.lives > 0)
    } else {
        q = challenge_question_for(model.frame, ch.level, ch.round + 1, challenge_variant(ch.attempts))
        next_ch = {
            ..ch,
            round: ch.round + 1,
            tries: challenge_tries_for(ch.level),
            answer: q.answer,
            question: q.question,
            hint_text: q.hint_text,
        }
        challenge_reply(model, next_ch, "", challenge_playing_lines(next_ch, [head]))
    }
}

challenge_finish : Model, Challenge, Str, Bool -> Model
challenge_finish = |model, ch, head, won| {
    final_ch = { ..ch, phase: if won { "won" } else { "lost" } }
    verdict = if won {
        "WIN challenge complete score=${U64.to_str(final_ch.score)} goal=${U64.to_str(final_ch.goal)} grade=${challenge_grade(final_ch)} correct=${U64.to_str(final_ch.correct)}/${U64.to_str(challenge_rounds)} - type next for a harder run banking ${U64.to_str(final_ch.score)}, restart to replay this level, or off/quit."
    } else {
        "LOSE challenge over score=${U64.to_str(final_ch.score)} goal=${U64.to_str(final_ch.goal)} grade=${challenge_grade(final_ch)} correct=${U64.to_str(final_ch.correct)}/${U64.to_str(challenge_rounds)} - type restart to retry this level, or off/quit."
    }
    lines = [head, verdict, challenge_hud(final_ch), challenge_buttons(final_ch)]
    challenge_reply(model, final_ch, "", lines)
}

challenge_view_lines : Model -> List(Str)
challenge_view_lines = |model| {
    ch = model.challenge
    if ch.phase == "playing" {
        [challenge_hud(ch), challenge_question_line(ch), challenge_buttons(ch)]
    } else if ch.phase == "won" or ch.phase == "lost" {
        [
            challenge_hud(ch),
            "Challenge ${ch.phase}: score=${U64.to_str(ch.score)} goal=${U64.to_str(ch.goal)} grade=${challenge_grade(ch)} correct=${U64.to_str(ch.correct)}/${U64.to_str(challenge_rounds)}",
            challenge_buttons(ch),
        ]
    } else if challenge_pristine(ch) {
        [
            "Goal: clear ${U64.to_str(challenge_rounds)} graph rounds at or above the goal score. Type challenge to play.",
            challenge_buttons(ch),
        ]
    } else {
        [
            "Banked: ${U64.to_str(ch.banked)} Level: ${U64.to_str(ch.level)} Goal: ${U64.to_str(challenge_goal_for(ch.level))} - type challenge or restart to play.",
            challenge_buttons(ch),
        ]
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
    nodes_table = Ui.table_with_caps(
        "D5 Polar Frame", Ui.default_table_caps,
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
    challenge_panel = Ui.panel(
        "Arcade Challenge",
        List.map(challenge_view_lines(model), |line| Ui.text(line)),
    )
    hud_suffix = if model.challenge.phase == "off" { "" } else { " | ${challenge_hud(model.challenge)}" }
    status = Ui.status_bar_text(
        "Graph Explorer",
        "viewer=${model.viewer} focus=${model.focus} radius=${U64.to_str(model.radius)} budget=${U64.to_str(model.budget)} nodes=${U64.to_str(List.len(model.frame.nodes))} vp=${U64.to_str(width)}x${U64.to_str(height)} | ${model.last_reply}${hud_suffix}",
    )
    actions = if model.challenge.phase == "playing" {
        [
            Ui.action("answer", "answer", "Answer (type answer <n>)"),
            Ui.action("hint", "hint", "Hint (-${U64.to_str(challenge_hint_cost_for(model.challenge.level))})"),
            Ui.action("render", "render", "Render Tree Floor"),
            Ui.action("restart", "restart", "Restart Level"),
            Ui.action("help", "help", "Help"),
            Ui.action("off", "off", "Challenge Off"),
            Ui.action("quit", "quit", "Quit"),
        ]
    } else if model.challenge.phase == "won" {
        [
            Ui.action("next", "next", "Next Harder Run"),
            Ui.action("restart", "restart", "Restart Level"),
            Ui.action("render", "render", "Render Tree Floor"),
            Ui.action("help", "help", "Help"),
            Ui.action("off", "off", "Challenge Off"),
            Ui.action("quit", "quit", "Quit"),
        ]
    } else if model.challenge.phase == "lost" {
        [
            Ui.action("challenge", "challenge", "Start Challenge"),
            Ui.action("restart", "restart", "Restart Level"),
            Ui.action("render", "render", "Render Tree Floor"),
            Ui.action("help", "help", "Help"),
            Ui.action("off", "off", "Challenge Off"),
            Ui.action("quit", "quit", "Quit"),
        ]
    } else if challenge_pristine(model.challenge) {
        [
            Ui.action("challenge", "challenge", "Start Challenge"),
            Ui.action("render", "render", "Render Tree Floor"),
            Ui.action("back", "back", "Back"),
            Ui.action("zoom_1", "zoom 1", "Zoom Radius 1"),
            Ui.action("zoom_2", "zoom 2", "Zoom Radius 2"),
            Ui.action("zoom_3", "zoom 3", "Zoom Radius 3"),
            Ui.action("zoom_4", "zoom 4", "Zoom Radius 4"),
            Ui.action("help", "help", "Help"),
            Ui.action("quit", "quit", "Quit"),
        ]
    } else {
        [
            Ui.action("challenge", "challenge", "Start Challenge"),
            Ui.action("restart", "restart", "Restart Level"),
            Ui.action("render", "render", "Render Tree Floor"),
            Ui.action("back", "back", "Back"),
            Ui.action("zoom_1", "zoom 1", "Zoom Radius 1"),
            Ui.action("zoom_2", "zoom 2", "Zoom Radius 2"),
            Ui.action("zoom_3", "zoom 3", "Zoom Radius 3"),
            Ui.action("zoom_4", "zoom 4", "Zoom Radius 4"),
            Ui.action("help", "help", "Help"),
            Ui.action("quit", "quit", "Quit"),
        ]
    }
    doc = Ui.doc(
        "Graph Explorer (D5)",
        Ui.document([
            Ui.page("Graph Explorer", [
                Ui.heading(1, "D5 Polar Graph Explorer"),
                Ui.panel("Nodes", [nodes_table]),
                floor_panel,
                challenge_panel,
                status,
            ]),
        ]),
        actions,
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
                { key: "badges", value: RocJson.from_strings(n.badges) },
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
            { key: "ignored_supersedes", value: RocJson.from_strings(f.ignored_supersedes) },
            { key: "skipped_unknown_verbs", value: RocJson.Number(U64.to_str(f.skipped_unknown_verbs)) },
            { key: "nodes", value: RocJson.Array(nodes_j) },
            { key: "edges", value: RocJson.Array(edges_j) },
            { key: "tree_floor", value: RocJson.String(f.tree_floor) },
        ])
    }
}

records : Model -> Str
records = |model| {
    ch = model.challenge
    challenge_entries = if challenge_pristine(ch) {
        []
    } else {
        [
            {
                key: "challenge",
                value: RocJson.Object([
                    { key: "phase", value: RocJson.String(ch.phase) },
                    { key: "level", value: RocJson.Number(U64.to_str(ch.level)) },
                    { key: "round", value: RocJson.Number(U64.to_str(ch.round)) },
                    { key: "lives", value: RocJson.Number(U64.to_str(ch.lives)) },
                    { key: "tries", value: RocJson.Number(U64.to_str(ch.tries)) },
                    { key: "score", value: RocJson.Number(U64.to_str(ch.score)) },
                    { key: "banked", value: RocJson.Number(U64.to_str(ch.banked)) },
                    { key: "streak", value: RocJson.Number(U64.to_str(ch.streak)) },
                    { key: "best_streak", value: RocJson.Number(U64.to_str(ch.best_streak)) },
                    { key: "goal", value: RocJson.Number(U64.to_str(ch.goal)) },
                    { key: "hints_used", value: RocJson.Number(U64.to_str(ch.hints_used)) },
                    { key: "correct", value: RocJson.Number(U64.to_str(ch.correct)) },
                    { key: "penalty", value: RocJson.Number(U64.to_str(ch.penalty)) },
                    { key: "attempts", value: RocJson.Number(U64.to_str(ch.attempts)) },
                ]),
            },
        ]
    }
    RocJson.encode_or(
        RocJson.Object(List.concat([
            { key: "app_id", value: RocJson.String("graph-explorer") },
            { key: "purity", value: RocJson.String("pure") },
            { key: "transclude_refs", value: RocJson.Array(List.map(graph_explorer_transclude_refs(model), |s| RocJson.String(s))) },
            { key: "viewer", value: RocJson.String(model.viewer) },
            { key: "focus", value: RocJson.String(model.focus) },
            { key: "radius", value: RocJson.Number(U64.to_str(model.radius)) },
            { key: "budget", value: RocJson.Number(U64.to_str(model.budget)) },
            { key: "verb_filter", value: RocJson.String(model.verb_filter) },
            { key: "since", value: RocJson.String(model.since) },
            { key: "history", value: RocJson.from_strings(model.history) },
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
        ], challenge_entries)),
    "{}")
}

snapshot : Model -> Str
snapshot = |model| {
    ch = model.challenge
    challenge_entries = if challenge_pristine(ch) {
        []
    } else {
        [
            { key: "ch_phase", value: RocJson.String(ch.phase) },
            { key: "ch_level", value: RocJson.Number(U64.to_str(ch.level)) },
            { key: "ch_round", value: RocJson.Number(U64.to_str(ch.round)) },
            { key: "ch_lives", value: RocJson.Number(U64.to_str(ch.lives)) },
            { key: "ch_tries", value: RocJson.Number(U64.to_str(ch.tries)) },
            { key: "ch_score", value: RocJson.Number(U64.to_str(ch.score)) },
            { key: "ch_banked", value: RocJson.Number(U64.to_str(ch.banked)) },
            { key: "ch_streak", value: RocJson.Number(U64.to_str(ch.streak)) },
            { key: "ch_best", value: RocJson.Number(U64.to_str(ch.best_streak)) },
            { key: "ch_goal", value: RocJson.Number(U64.to_str(ch.goal)) },
            { key: "ch_answer", value: RocJson.Number(U64.to_str(ch.answer)) },
            { key: "ch_question", value: RocJson.String(ch.question) },
            { key: "ch_hint", value: RocJson.String(ch.hint_text) },
            { key: "ch_hints", value: RocJson.Number(U64.to_str(ch.hints_used)) },
            { key: "ch_correct", value: RocJson.Number(U64.to_str(ch.correct)) },
            { key: "ch_penalty", value: RocJson.Number(U64.to_str(ch.penalty)) },
            { key: "ch_hint_round", value: RocJson.Number(U64.to_str(ch.hint_round)) },
            { key: "ch_attempts", value: RocJson.Number(U64.to_str(ch.attempts)) },
        ]
    }
    RocJson.encode_or(
        RocJson.Object(List.concat([
            { key: "v", value: RocJson.String("GE1") },
            { key: "viewer", value: RocJson.String(model.viewer) },
            { key: "focus", value: RocJson.String(model.focus) },
            { key: "radius", value: RocJson.Number(U64.to_str(model.radius)) },
            { key: "budget", value: RocJson.Number(U64.to_str(model.budget)) },
            { key: "verb_filter", value: RocJson.String(model.verb_filter) },
            { key: "since", value: RocJson.String(model.since) },
            { key: "history", value: RocJson.from_strings(model.history) },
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
            { key: "stdio_lines", value: RocJson.from_strings(model.stdio_lines) },
        ], challenge_entries)),
    "{}")
}

restore : Str -> Model
restore = |raw| {
    match RocJson.decode(raw) {
        Err(_) => init(0)
        Ok(doc) =>
            if RocJson.get_string_or(doc, "v", "") != "GE1" {
                init(0)
            } else {
                viewer = RocJson.get_string_or(doc, "viewer", "bob")
                focus = RocJson.get_string_or(doc, "focus", "obj-root")
                r_raw = RocJson.get_number_u64_or(doc, "radius", 2)
                radius = if r_raw >= 1 and r_raw <= 4 { r_raw } else { 2 }
                b_raw = RocJson.get_number_u64_or(doc, "budget", 50)
                budget = if b_raw >= 1 and b_raw <= 2000 { b_raw } else { 50 }
                vf = RocJson.get_string_or(doc, "verb_filter", "")
                since = RocJson.get_string_or(doc, "since", "")
                hist_all = List.fold(json_arr_or(doc, "history"), [], |acc, it| match RocJson.as_string(it) {
                    Ok(s) => List.append(acc, s)
                    Err(_) => acc
                })
                hist = if List.len(hist_all) > 50 {
                    List.sublist(hist_all, { start: List.len(hist_all) - 50, len: 50 })
                } else {
                    hist_all
                }
                f = build_d5_frame(default_objects, default_links, viewer, focus, radius, budget, vf, since)
                reply = RocJson.get_string_or(doc, "last_reply", "RESTORED")
                lines_all = List.map(json_arr_or(doc, "stdio_lines"), |it| match RocJson.as_string(it) {
                    Ok(s) => s
                    Err(_) => ""
                })
                lines = if List.len(lines_all) > 100 {
                    List.sublist(lines_all, { start: 0, len: 100 })
                } else {
                    lines_all
                }
                restored_challenge = restore_challenge(doc, f)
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
                        intent: RocJson.get_string_or(doc, "li_intent", ""),
                        target_id: RocJson.get_string_or(doc, "li_target", ""),
                        ok: RocJson.get_bool_or(doc, "li_ok", Bool.True),
                        error: RocJson.get_string_or(doc, "li_error", ""),
                        frame_changes: RocJson.get_bool_or(doc, "li_fc", Bool.False),
                        claim_untrusted: RocJson.get_bool_or(doc, "li_cu", Bool.False),
                        uri_shape: RocJson.get_string_or(doc, "li_uri", ""),
                    },
                    last_error: RocJson.get_string_or(doc, "last_error", ""),
                    steps: clamp_u64(RocJson.get_number_u64_or(doc, "steps", 0), 999999999),
                    last_reply: reply,
                    stdio_lines: if List.is_empty(lines) { split_lines_str(f.tree_floor) } else { lines },
                    challenge: restored_challenge,
                }
            }
    }
}

restore_challenge : RocJson, Frame -> Challenge
restore_challenge = |doc, frame| {
    phase = RocJson.get_string_or(doc, "ch_phase", "off")
    level_raw = RocJson.get_number_u64_or(doc, "ch_level", 1)
    level = if level_raw < 1 { 1 } else { clamp_u64(level_raw, 99) }
    # Banked is clamped to what won runs at lower levels could have banked;
    # a forged bank at level 1 restores as 0.
    banked = clamp_u64(RocJson.get_number_u64_or(doc, "ch_banked", 0), challenge_banked_cap(level))
    round = RocJson.get_number_u64_or(doc, "ch_round", 0)
    penalty = clamp_u64(RocJson.get_number_u64_or(doc, "ch_penalty", 0), 999999)
    attempts = clamp_u64(RocJson.get_number_u64_or(doc, "ch_attempts", 0), 9999)
    if (phase == "playing" or phase == "won" or phase == "lost") and round >= 1 and round <= challenge_rounds and !(phase == "playing" and !frame.ok) {
        completed = if phase == "playing" { RocNum.sub_floor(round, 1) } else { challenge_rounds }
        correct = clamp_u64(RocJson.get_number_u64_or(doc, "ch_correct", 0), completed)
        failures = RocNum.sub_floor(completed, correct)
        lives_cap = challenge_lives_for(level)
        # Lives are derived, never trusted: failures already spent them.
        lives = RocNum.sub_floor(lives_cap, failures)
        tries_cap = challenge_tries_for(level)
        tries_raw = clamp_u64(RocJson.get_number_u64_or(doc, "ch_tries", tries_cap), tries_cap)
        # Score is capped at what the correct rounds could have earned, so
        # a forged score with no correct rounds restores as 0.
        score = clamp_u64(RocJson.get_number_u64_or(doc, "ch_score", 0), challenge_score_cap(level, completed, correct))
        streak = clamp_u64(RocJson.get_number_u64_or(doc, "ch_streak", 0), correct)
        # A playing round's question/answer/hint are re-derived from the
        # restored visible frame, never trusted from the snapshot. A run
        # whose failures already spent every life is lost, and a "won"
        # claim must be a finished round 5, alive, at or above the goal.
        derived = challenge_question_for(frame, level, round, challenge_variant(attempts))
        phase_adj = if phase == "playing" and failures >= lives_cap {
            "lost"
        } else if phase == "won" and (round != challenge_rounds or score < challenge_goal_for(level) or failures >= lives_cap) {
            "lost"
        } else {
            phase
        }
        {
            phase: phase_adj,
            level: level,
            round: round,
            lives: lives,
            tries: if phase_adj == "playing" and tries_raw < 1 { 1 } else { tries_raw },
            score: score,
            banked: banked,
            streak: streak,
            best_streak: clamp_u64(RocJson.get_number_u64_or(doc, "ch_best", 0), correct),
            goal: challenge_goal_for(level),
            answer: if phase_adj == "playing" { derived.answer } else { clamp_u64(RocJson.get_number_u64_or(doc, "ch_answer", 0), 999999999) },
            question: if phase_adj == "playing" { derived.question } else { RocJson.get_string_or(doc, "ch_question", "") },
            hint_text: if phase_adj == "playing" { derived.hint_text } else { RocJson.get_string_or(doc, "ch_hint", "") },
            hints_used: clamp_u64(RocJson.get_number_u64_or(doc, "ch_hints", 0), round),
            correct: correct,
            penalty: penalty,
            hint_round: clamp_u64(RocJson.get_number_u64_or(doc, "ch_hint_round", 0), round),
            attempts: attempts,
        }
    } else {
        { ..idle_challenge, level: level, banked: banked, penalty: penalty, attempts: attempts }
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
        ba = RocText.byte_at(a, idx)
        bb = RocText.byte_at(b, idx)
        if ba != bb { ba < bb } else { bytes_lt(a, b, idx + 1) }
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

digit_val : List(U8), U64 -> U64
digit_val = |bytes, idx| {
    b = RocText.byte_at(bytes, idx)
    if b >= 48 and b <= 57 { (b - 48).to_u64() } else { 99 }
}

# Accept YYYY-MM-DD with an optional T... time suffix; anything else is
# refused instead of silently string-compared against link claims.
is_iso_since : Str -> Bool
is_iso_since = |raw| {
    bytes = Str.to_utf8(raw)
    len = List.len(bytes)
    if len < 10 {
        Bool.False
    } else {
    month = digit_val(bytes, 5) * 10 + digit_val(bytes, 6)
    day = digit_val(bytes, 8) * 10 + digit_val(bytes, 9)
    digit_val(bytes, 0) <= 9
        and digit_val(bytes, 1) <= 9
        and digit_val(bytes, 2) <= 9
        and digit_val(bytes, 3) <= 9
        and RocText.byte_at(bytes, 4) == 45
        and RocText.byte_at(bytes, 7) == 45
        and month >= 1
        and month <= 12
        and day >= 1
        and day <= 31
        and (len == 10 or RocText.byte_at(bytes, 10) == 84)
    }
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
        b = RocText.byte_at(bytes, idx)
        if acc > 1800000000000000000 {
            Err(BadU64)
        } else if b >= 48 and b <= 57 {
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
split_lines_str = |s| List.map(Line.split_newlines_bytes(Str.to_utf8(s)), RocText.text_of)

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
    if idx >= len { len } else if RocText.byte_at(bytes, idx) == 32 or RocText.byte_at(bytes, idx) == 9 { skip_sp(bytes, idx + 1, len) } else { idx }

skip_non_sp : List(U8), U64, U64 -> U64
skip_non_sp = |bytes, idx, len|
    if idx >= len { len } else if RocText.byte_at(bytes, idx) != 32 and RocText.byte_at(bytes, idx) != 9 { skip_non_sp(bytes, idx + 1, len) } else { idx }

lower_ascii : Str -> Str
lower_ascii = |s| RocText.text_of(List.map(Str.to_utf8(s), RocText.lower_byte))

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
    j_priv = RocJson.encode_or(encode_frame_json(f_priv), "{}")
    j_miss = RocJson.encode_or(encode_frame_json(f_miss), "{}")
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
    RocJson.encode_or(encode_frame_json(f1), "{}") == RocJson.encode_or(encode_frame_json(f2), "{}")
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

expect {
    # Arcade challenge win: visible frame is 5 nodes, ring1=3, 5 edges,
    # more(1)+non-tree(1)=2, max angle 43690. Hint before round 4 costs 30.
    # Score: 100 + 175 + 250 - 30 + 325 + 400 = 1220, grade S, then `next`
    # banks 1220 into level 2; attempt 2 rotates the round order, so round 1
    # asks the level-2 beyond-focus count (4) instead of repeating round 1.
    play = |cmds| List.fold(cmds, init(0), |m, c| update(m, 1, c))
    started = play(["challenge"])
    won = play(["challenge", "answer 5", "3", "answer 5", "hint", "answer 2", "answer 43690"])
    next_run = update(won, 1, "next")
    next_scored = update(next_run, 1, "answer 4")
    started.challenge.phase == "playing"
        and started.challenge.round == 1
        and started.challenge.lives == 3
        and started.challenge.tries == 3
        and Str.contains(started.last_reply, "HUD Goal: 600 Score: 0")
        and Str.contains(view(started), "Buttons: [answer] [hint] [render] [restart] [help] [off] [quit]")
        and Str.contains(view(init(0)), "Buttons: [challenge] [render] [back] [zoom 1] [zoom 2] [zoom 3] [zoom 4] [help] [quit]")
        and !Str.contains(view(started), "obj-private")
        and !Str.contains(stdio_view(started), "Alice Private")
        and !Str.contains(records(started), "obj-private")
        and !Str.contains(records(started), "\"answer\"")
        and won.challenge.phase == "won"
        and won.challenge.score == 1220
        and won.challenge.correct == 5
        and won.challenge.streak == 5
        and won.challenge.lives == 3
        and won.challenge.hints_used == 1
        and Str.contains(won.last_reply, "WIN challenge complete score=1220 goal=600 grade=S")
        and Str.contains(view(won), "Buttons: [next] [restart] [render] [help] [off] [quit]")
        and next_run.challenge.phase == "playing"
        and next_run.challenge.level == 2
        and next_run.challenge.banked == 1220
        and next_run.challenge.score == 0
        and next_run.challenge.goal == 700
        and Str.contains(next_run.last_reply, "NEXT harder run: banked=1220")
        and next_scored.challenge.score == 150
        and next_scored.challenge.round == 2
}

expect {
    # Arcade challenge lose: 3 wrong tries cost a life and advance a round;
    # DANGER shows on the last try of the last life, then the run is lost.
    play = |cmds| List.fold(cmds, init(0), |m, c| update(m, 1, c))
    wrong = "answer 99"
    after_round1 = play(["challenge", wrong, wrong, wrong])
    danger = play(["challenge", wrong, wrong, wrong, wrong, wrong, wrong, wrong, wrong])
    lost = update(danger, 1, wrong)
    after_round1.challenge.round == 2
        and after_round1.challenge.lives == 2
        and after_round1.challenge.tries == 3
        and after_round1.challenge.score == 0
        and danger.challenge.round == 3
        and danger.challenge.lives == 1
        and danger.challenge.tries == 1
        and Str.contains(danger.last_reply, "DANGER: last try and last life")
        and Str.contains(view(danger), "DANGER: last try and last life")
        and lost.challenge.phase == "lost"
        and lost.challenge.lives == 0
        and Str.contains(lost.last_reply, "LOSE challenge over score=0 goal=600 grade=F")
        and update(lost, 1, "next").challenge.phase == "lost"
        and update(lost, 1, "challenge").challenge.phase == "playing"
}

expect {
    # Hint at score 0 carries a 30-point penalty into the next award;
    # invalid answers spend no try; frame-changing commands lock while
    # playing and unlock on off/quit; idle bare numbers and quit are unchanged.
    play = |cmds| List.fold(cmds, init(0), |m, c| update(m, 1, c))
    hinted = play(["challenge", "hint"])
    scored = update(hinted, 1, "answer 5")
    invalid = play(["challenge", "answer nope"])
    locked = play(["challenge", "zoom 4"])
    locked_focus = play(["challenge", "focus obj-reply-1"])
    off = update(locked, 1, "off")
    quit_mid = play(["challenge", "quit"])
    hinted.challenge.score == 0
        and hinted.challenge.penalty == 30
        and Str.contains(hinted.last_reply, "HINT (-30 points)")
        and scored.challenge.score == 70
        and scored.challenge.penalty == 0
        and invalid.challenge.tries == 3
        and invalid.last_error == "invalid_answer"
        and locked.radius == 2
        and locked.last_error == "challenge_locked"
        and locked_focus.focus == "obj-root"
        and off.challenge.phase == "off"
        and update(off, 1, "zoom 4").radius == 4
        and quit_mid.challenge.phase == "off"
        and Str.contains(quit_mid.last_reply, "CHALLENGE OFF")
        and Str.contains(quit_mid.last_reply, "BYE")
        and update(init(0), 1, "5").last_error == "unknown_command"
        and update(init(0), 1, "quit").last_reply == "BYE"
        and update(init(0), 1, "answer 5").last_error == "no_challenge"
}

expect {
    # Snapshot round-trip mid-challenge; idle records/snapshot carry no
    # challenge fields (byte-identical to pre-challenge); a legacy GE1
    # snapshot without ch_* keys restores explorer state, challenge off.
    play = |cmds| List.fold(cmds, init(0), |m, c| update(m, 1, c))
    mid = play(["challenge", "answer 5", "hint"])
    restored = restore(snapshot(mid))
    legacy = restore("{\"v\":\"GE1\",\"viewer\":\"bob\",\"focus\":\"obj-reply-1\",\"radius\":3,\"budget\":50,\"verb_filter\":\"\",\"since\":\"\",\"history\":[\"obj-root\"],\"li_intent\":\"\",\"li_target\":\"\",\"li_ok\":true,\"li_error\":\"\",\"li_fc\":false,\"li_cu\":false,\"li_uri\":\"\",\"last_error\":\"\",\"steps\":2,\"last_reply\":\"ZOOM radius=3 nodes=5\",\"stdio_lines\":[\"[0] obj-reply-1\"]}")
    snapshot(restored) == snapshot(mid)
        and records(restored) == records(mid)
        and view(restored) == view(mid)
        and restored.challenge.phase == "playing"
        and restored.challenge.round == 2
        and restored.challenge.score == 70
        and !Str.contains(records(init(0)), "challenge")
        and !Str.contains(snapshot(init(0)), "ch_")
        and legacy.focus == "obj-reply-1"
        and legacy.radius == 3
        and legacy.steps == 2
        and legacy.challenge.phase == "off"
        and legacy.challenge.banked == 0
        and !Str.contains(snapshot(legacy), "ch_")
}

expect {
    # Second pass: case-insensitive commands/ids/viewer, extra or empty
    # input refused with guidance, one hint per round, unpaid hint penalty
    # survives off/restart (no hint farming), tiny frames cannot start a
    # run, restart preserves the explorer setup, huge answers cannot
    # overflow the parser.
    play = |cmds| List.fold(cmds, init(0), |m, c| update(m, 1, c))
    hinted = play(["CHALLENGE", "Hint", "HINT"])
    off = update(hinted, 1, "off")
    restarted = update(off, 1, "restart")
    # Attempt 2 rotates the round order: round 1 now asks the ring-1 count.
    scored = update(restarted, 1, "ANSWER 3")
    extra = play(["challenge", "answer 5 6"])
    huge = play(["challenge", "answer 99999999999999999999999"])
    tiny = play(["budget 2", "challenge"])
    setup = play(["focus obj-reply-1", "challenge", "answer 6", "restart"])
    hinted.challenge.hints_used == 1
        and hinted.challenge.penalty == 30
        and hinted.last_error == "hint_already_used"
        and off.challenge.phase == "off"
        and off.challenge.penalty == 30
        and Str.contains(snapshot(off), "ch_penalty")
        and restarted.challenge.phase == "playing"
        and restarted.challenge.penalty == 30
        and scored.challenge.score == 70
        and scored.challenge.penalty == 0
        and extra.last_error == "unexpected_argument"
        and extra.challenge.tries == 3
        and extra.challenge.round == 1
        and huge.last_error == "invalid_answer"
        and huge.challenge.tries == 3
        and tiny.last_error == "challenge_unavailable"
        and tiny.challenge.phase == "off"
        and setup.focus == "obj-reply-1"
        and setup.challenge.phase == "playing"
        and setup.challenge.round == 1
        and setup.challenge.score == 0
        and Str.contains(setup.last_reply, "RESTART")
        and update(init(0), 1, "").last_error == "empty_command"
        and update(init(0), 1, "bogus").last_error == "unknown_command"
        and Str.contains(update(init(0), 1, "bogus").last_reply, "Buttons: [challenge]")
        and update(init(0), 1, "hint xyz").last_error == "unexpected_argument"
        and update(init(0), 1, "Focus OBJ-REPLY-1").focus == "obj-reply-1"
        and update(init(0), 1, "viewer ALICE").viewer == "alice"
        and update(init(0), 1, "viewer ALICE").frame.ok
}

expect {
    # Tampered snapshots are not trusted: a playing round's answer/question
    # are re-derived from the visible frame, score/streak/correct are
    # capped at what the completed rounds could have earned, a fake "won"
    # (not a finished round 5 at goal) restores as lost, and level 3 asks
    # the harder combined-count question (5 nodes + 5 edges + 1 badge).
    snap = |ch| "{\"v\":\"GE1\",\"viewer\":\"bob\",\"focus\":\"obj-root\",\"radius\":2,\"budget\":50,\"verb_filter\":\"\",\"since\":\"\",\"history\":[],\"li_intent\":\"\",\"li_target\":\"\",\"li_ok\":true,\"li_error\":\"\",\"li_fc\":false,\"li_cu\":false,\"li_uri\":\"\",\"last_error\":\"\",\"steps\":0,\"last_reply\":\"x\",\"stdio_lines\":[\"x\"],${ch}}"
    tampered = restore(snap("\"ch_phase\":\"playing\",\"ch_level\":1,\"ch_round\":1,\"ch_lives\":3,\"ch_tries\":3,\"ch_score\":999999,\"ch_banked\":0,\"ch_streak\":5,\"ch_best\":5,\"ch_goal\":1,\"ch_answer\":999,\"ch_question\":\"fake\",\"ch_hint\":\"fake\",\"ch_hints\":0,\"ch_correct\":5,\"ch_penalty\":0"))
    fake_won = restore(snap("\"ch_phase\":\"won\",\"ch_level\":1,\"ch_round\":1,\"ch_lives\":3,\"ch_tries\":3,\"ch_score\":9999,\"ch_banked\":0,\"ch_streak\":5,\"ch_best\":5,\"ch_goal\":600,\"ch_answer\":5,\"ch_question\":\"q\",\"ch_hint\":\"h\",\"ch_hints\":0,\"ch_correct\":5,\"ch_penalty\":0"))
    level3 = restore(snap("\"ch_phase\":\"playing\",\"ch_level\":3,\"ch_round\":1,\"ch_lives\":3,\"ch_tries\":3,\"ch_score\":0,\"ch_banked\":0,\"ch_streak\":0,\"ch_best\":0,\"ch_goal\":800,\"ch_answer\":0,\"ch_question\":\"\",\"ch_hint\":\"\",\"ch_hints\":0,\"ch_correct\":0,\"ch_penalty\":0"))
    tampered.challenge.phase == "playing"
        and tampered.challenge.answer == 5
        and tampered.challenge.score == 0
        and tampered.challenge.streak == 0
        and tampered.challenge.correct == 0
        and tampered.challenge.goal == 600
        and Str.contains(tampered.challenge.question, "visible nodes")
        and update(tampered, 1, "answer 5").challenge.score == 100
        and fake_won.challenge.phase == "lost"
        and update(fake_won, 1, "next").challenge.phase == "lost"
        and update(fake_won, 1, "restart").challenge.phase == "playing"
        and level3.challenge.answer == 11
        and level3.challenge.goal == 800
        and Str.contains(level3.challenge.question, "badges")
        and update(level3, 1, "answer 11").challenge.score == 200
}

expect {
    # Third pass: every declared button works verbatim ([answer] is a
    # no-try prompt), render/help while playing keep HUD + Buttons, aliases
    # drive the same commands, unknown filter verbs and malformed since
    # dates are refused with guidance, and a zoom-1 frame is too small.
    play = |cmds| List.fold(cmds, init(0), |m, c| update(m, 1, c))
    prompt = play(["challenge", "answer"])
    rendered = update(prompt, 1, "render")
    helped = update(prompt, 1, "help")
    button_path = play(["challenge", "answer", "render", "help", "hint", "restart", "off", "quit"])
    aliased = play(["play", "guess 5"])
    reset_run = play(["challenge", "reset"])
    offed = play(["challenge", "off"])
    lost = play(["challenge", "answer 99", "answer 99", "answer 99", "answer 99", "answer 99", "answer 99", "answer 99", "answer 99", "answer 99"])
    prompt.challenge.tries == 3
        and prompt.last_error == ""
        and Str.contains(prompt.last_reply, "ANSWER prompt")
        and Str.contains(stdio_view(rendered), "<- reply:")
        and Str.contains(stdio_view(rendered), "HUD Goal: 600")
        and Str.contains(stdio_view(rendered), "Buttons: [answer] [hint] [render] [restart] [help] [off] [quit]")
        and Str.contains(stdio_view(helped), "Buttons: [answer]")
        and button_path.challenge.phase == "off"
        and button_path.challenge.penalty == 30
        and button_path.last_reply == "BYE"
        and aliased.challenge.score == 100
        and aliased.challenge.round == 2
        and Str.contains(reset_run.challenge.question, "ring 1")
        and update(reset_run, 1, "answer 3").challenge.score == 100
        and play(["challenge start"]).challenge.phase == "playing"
        and play(["challenge", "stop"]).challenge.phase == "off"
        and update(init(0), 1, "q").last_reply == "BYE"
        and Str.contains(update(init(0), 1, "h").last_reply, "COMMANDS:")
        and update(init(0), 1, "continue").last_error == "next_unavailable"
        and update(init(0), 1, "filter teleport").last_error == "unknown_verb"
        and update(init(0), 1, "filter teleport").verb_filter == ""
        and Str.contains(update(init(0), 1, "filter teleport").last_reply, "Buttons: [challenge]")
        and update(init(0), 1, "filter reply").last_error == ""
        and update(init(0), 1, "since garbage").last_error == "invalid_since"
        and update(init(0), 1, "since 2026-13-01").last_error == "invalid_since"
        and update(init(0), 1, "since 2026-11-01").frame.claims_untrusted
        and Str.contains(update(init(0), 1, "5").last_reply, "bare numbers only answer")
        and Str.contains(view(offed), "Buttons: [challenge] [restart] [render]")
        and lost.challenge.phase == "lost"
        and Str.contains(view(lost), "Buttons: [challenge] [restart] [render] [help] [off] [quit]")
        and play(["zoom 1", "challenge"]).last_error == "challenge_unavailable"
        and play(["zoom 1", "challenge"]).challenge.phase == "off"
}

expect {
    # Forged snapshots cannot farm: banked is capped by lower-level perfect
    # runs, score by what the correct rounds could have earned, lives are
    # derived from failures, best/hints are capped, a run that already
    # spent every life restores as lost, and steps/history are clamped.
    snap = |ch| "{\"v\":\"GE1\",\"viewer\":\"bob\",\"focus\":\"obj-root\",\"radius\":2,\"budget\":50,\"verb_filter\":\"\",\"since\":\"\",\"history\":[],\"li_intent\":\"\",\"li_target\":\"\",\"li_ok\":true,\"li_error\":\"\",\"li_fc\":false,\"li_cu\":false,\"li_uri\":\"\",\"last_error\":\"\",\"steps\":0,\"last_reply\":\"x\",\"stdio_lines\":[\"x\"],${ch}}"
    forged_bank = restore(snap("\"ch_phase\":\"playing\",\"ch_level\":1,\"ch_round\":2,\"ch_lives\":3,\"ch_tries\":3,\"ch_score\":200,\"ch_banked\":999999,\"ch_streak\":5,\"ch_best\":5,\"ch_goal\":600,\"ch_answer\":999,\"ch_question\":\"fake\",\"ch_hint\":\"fake\",\"ch_hints\":99,\"ch_correct\":0,\"ch_penalty\":0,\"ch_attempts\":1"))
    forged_dead = restore(snap("\"ch_phase\":\"playing\",\"ch_level\":1,\"ch_round\":5,\"ch_lives\":3,\"ch_tries\":3,\"ch_score\":950,\"ch_banked\":0,\"ch_streak\":0,\"ch_best\":0,\"ch_goal\":600,\"ch_answer\":0,\"ch_question\":\"\",\"ch_hint\":\"\",\"ch_hints\":0,\"ch_correct\":0,\"ch_penalty\":0,\"ch_attempts\":1"))
    forged_won = restore(snap("\"ch_phase\":\"won\",\"ch_level\":1,\"ch_round\":5,\"ch_lives\":3,\"ch_tries\":3,\"ch_score\":9999,\"ch_banked\":999999,\"ch_streak\":5,\"ch_best\":5,\"ch_goal\":600,\"ch_answer\":0,\"ch_question\":\"q\",\"ch_hint\":\"h\",\"ch_hints\":0,\"ch_correct\":5,\"ch_penalty\":0,\"ch_attempts\":1"))
    capped = restore(snap("\"ch_phase\":\"playing\",\"ch_level\":1,\"ch_round\":2,\"ch_lives\":3,\"ch_tries\":3,\"ch_score\":100,\"ch_banked\":0,\"ch_streak\":1,\"ch_best\":5,\"ch_goal\":600,\"ch_answer\":0,\"ch_question\":\"\",\"ch_hint\":\"\",\"ch_hints\":99,\"ch_correct\":1,\"ch_penalty\":0,\"ch_attempts\":1"))
    hist60 = Str.join_with(List.repeat("\"obj-root\"", 60), ",")
    bloated = restore("{\"v\":\"GE1\",\"viewer\":\"bob\",\"focus\":\"obj-root\",\"radius\":2,\"budget\":50,\"verb_filter\":\"\",\"since\":\"\",\"history\":[${hist60}],\"li_intent\":\"\",\"li_target\":\"\",\"li_ok\":true,\"li_error\":\"\",\"li_fc\":false,\"li_cu\":false,\"li_uri\":\"\",\"last_error\":\"\",\"steps\":2000000000,\"last_reply\":\"x\",\"stdio_lines\":[\"x\"]}")
    forged_bank.challenge.score == 0
        and forged_bank.challenge.banked == 0
        and forged_bank.challenge.lives == 2
        and forged_bank.challenge.best_streak == 0
        and forged_bank.challenge.hints_used == 2
        and forged_bank.challenge.streak == 0
        and forged_bank.challenge.answer == 3
        and forged_dead.challenge.phase == "lost"
        and forged_dead.challenge.score == 0
        and forged_dead.challenge.lives == 0
        and update(forged_dead, 1, "next").challenge.phase == "lost"
        and forged_won.challenge.phase == "won"
        and forged_won.challenge.score == 1250
        and forged_won.challenge.banked == 0
        and update(forged_won, 1, "next").challenge.banked == 1250
        and update(forged_won, 1, "next").challenge.level == 2
        and capped.challenge.best_streak == 1
        and capped.challenge.hints_used == 2
        and capped.challenge.score == 100
        and capped.challenge.lives == 3
        and List.len(bloated.history) == 50
        and bloated.steps == 999999999
        and bloated.challenge.phase == "off"
}

expect {
    # Escalation and rotation: level 4 has 2 lives and a 60-point hint,
    # level 7 has 1 life, 2 tries, and a 90-point hint (debt at score 0);
    # each restart rotates which statistic round 1 asks.
    play = |cmds| List.fold(cmds, init(0), |m, c| update(m, 1, c))
    snap = |ch| "{\"v\":\"GE1\",\"viewer\":\"bob\",\"focus\":\"obj-root\",\"radius\":2,\"budget\":50,\"verb_filter\":\"\",\"since\":\"\",\"history\":[],\"li_intent\":\"\",\"li_target\":\"\",\"li_ok\":true,\"li_error\":\"\",\"li_fc\":false,\"li_cu\":false,\"li_uri\":\"\",\"last_error\":\"\",\"steps\":0,\"last_reply\":\"x\",\"stdio_lines\":[\"x\"],${ch}}"
    level4 = restore(snap("\"ch_phase\":\"playing\",\"ch_level\":4,\"ch_round\":1,\"ch_lives\":3,\"ch_tries\":3,\"ch_score\":0,\"ch_banked\":0,\"ch_streak\":0,\"ch_best\":0,\"ch_goal\":900,\"ch_answer\":0,\"ch_question\":\"\",\"ch_hint\":\"\",\"ch_hints\":0,\"ch_correct\":0,\"ch_penalty\":0,\"ch_attempts\":1"))
    level7 = restore(snap("\"ch_phase\":\"playing\",\"ch_level\":7,\"ch_round\":1,\"ch_lives\":3,\"ch_tries\":3,\"ch_score\":0,\"ch_banked\":0,\"ch_streak\":0,\"ch_best\":0,\"ch_goal\":1200,\"ch_answer\":0,\"ch_question\":\"\",\"ch_hint\":\"\",\"ch_hints\":0,\"ch_correct\":0,\"ch_penalty\":0,\"ch_attempts\":1"))
    level7_hinted = update(level7, 1, "hint")
    rotated = play(["challenge", "restart"])
    rotated2 = play(["challenge", "restart", "restart"])
    level4.challenge.lives == 2
        and level4.challenge.tries == 3
        and Str.contains(view(level4), "Hint costs 60 points")
        and level7.challenge.lives == 1
        and level7.challenge.tries == 2
        and Str.contains(view(level7), "Hint costs 90 points")
        and Str.contains(view(level7), "DANGER: one life left")
        and level7_hinted.challenge.penalty == 90
        and level7_hinted.challenge.score == 0
        and Str.contains(level7_hinted.last_reply, "HINT (-90 points)")
        and Str.contains(rotated.challenge.question, "ring 1")
        and update(rotated, 1, "answer 3").challenge.score == 100
        and Str.contains(update(rotated, 1, "answer 3").challenge.question, "visible edges")
        and Str.contains(rotated2.challenge.question, "visible edges")
        and update(rotated2, 1, "answer 5").challenge.score == 100
}

# --- Shared Primitives & Transclude integration -----------------------------

canonical_item_uri : Str -> Str
canonical_item_uri = |id| Primitives.canonical_uri("graph-explorer", "node", id)

expect {
    u = canonical_item_uri("n-1")
    u == "id.graph-explorer/v1:node:n-1"
        and Primitives.extract_refs("See [[note:index]]") == ["note:index"]
        and (match Transclude.parse_directives("@ref(target=\"${u}\")") { Ok(d) => List.len(d) == 1, Err(_) => Bool.False })
}

graph_explorer_transclude_refs : Model -> List(Str)
graph_explorer_transclude_refs = |model|
    List.fold(model.frame.nodes, [], |acc, n| {
        match Transclude.parse_directives(n.id) {
            Ok(dirs) => List.concat(acc, List.map(dirs, |d| d.target))
            Err(_) => acc
        }
    })

expect Str.contains(records(init(0)), "\"transclude_refs\":")
