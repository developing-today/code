import primitives.Primitives
import transclude.Transclude
import graph.Graph
import lib.Line
import lib.RocCap
import lib.RocJson
import lib.Ui
import lib.RocText
import kit.Commands
import primitives.OptionalCap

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
##   costs points (paid from score first, any shortfall becomes debt taken
##   from future points -- never free, capped at 3 per round, and debt
##   survives restart/retry/quit), `next`
##   after a win banks the score into a harder round, `next` after a loss
##   retries the same round with the unbanked score forfeited, `restart`
##   replays the current round keeping graph/banked/round, and `quit`
##   leaves the game back to the graph commands. The init seed and an
##   attempt counter (bumped on restart/retry/quit) rotate the question
##   numbers, so memorised answers and bought hints do not replay; seed 0,
##   attempt 0 is the legacy round. Commands and answers are
##   case-insensitive; malformed answers and stray extra arguments are
##   refused with a notice and never take a strike or wipe state.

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
    read_ref : Str,
    read_id : Str,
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
    game_seed : U64,
    game_attempt : U64,
    game_hints : U64,
    game_debt : U64,
    refused_caps : List(Str),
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
init = |seed| {
    read_ref: "",
    read_id: "",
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
    game_seed: if seed > 999 { 999 } else { seed },
    game_attempt: 0,
    game_hints: 0,
    game_debt: 0,
    refused_caps: [],
}

stdio_init : U64 -> Model
stdio_init = |seed| init(seed)

# --- WASM / World update ---------------------------------------------------

update : Model, U64, Str -> Model
update = |m, pid, raw| {
    cap_res = OptionalCap.handle_cap_event(m.refused_caps, raw)
    if cap_res.handled {
        if pid == 0 and m.read_ref != "" {
            { ..id_raw_update({ ..m, refused_caps: cap_res.refused_caps }, pid, raw), refused_caps: cap_res.refused_caps }
        } else {
            { ..m, refused_caps: cap_res.refused_caps, stdio_reply: cap_res.notice }
        }
    } else {
        { ..id_raw_update({ ..m, refused_caps: cap_res.refused_caps }, pid, raw), refused_caps: cap_res.refused_caps }
    }
}

id_raw_update : Model, U64, Str -> Model
id_raw_update = |model, pid, ev| {
    if pid == 0 {
        reply = RocCap.parse_result(ev)
        if model.read_ref != "" and reply.is_result and reply.id == model.read_id {
            done = { ..model, read_ref: "", read_id: "", events: model.events + 1, last_participant: 0, last_payload: "inspect", outcome: "unavailable", stdio_reply: "Graph object unavailable" }
            if !reply.ok {
                done
            } else {
                match RocCap.graph_text(reply.value) {
                    Ok(found) => { ..done, outcome: "inspected", stdio_reply: "Graph text ${found.ref}\n${found.text}" }
                    Err(_) => { ..done, stdio_reply: "Choose a small UTF-8 text object" }
                }
            }
        } else {
            model
        }
    } else if pid != 0 and Str.starts_with(ev, "inspect ") {
        ref = tail_after_first_space(ev)
        if Graph.is_descriptor_id(ref) and model.read_ref == "" {
            next = model.events + 1
            { ..model, read_id: "read${next.to_str()}", read_ref: ref, events: next, last_participant: pid, last_payload: "inspect", outcome: "reading", stdio_reply: "Reading public graph text…" }
        } else {
            { ..model, stdio_reply: "Use inspect with one exact graph ID and wait for the current read" }
        }
    } else {
        Commands.route_event(model, pid, ev, { json: apply_json_cmd, line: apply_line_cmd })
    }
}

apply_json_cmd : Model, RocJson -> Model
apply_json_cmd = |model, doc| {
    kind = lower_ascii(RocJson.get_string_or(doc, "kind", ""))
    if kind == "object" or kind == "upsertobject" {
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
        { ..m1, stdio_reply: if m1.outcome == "refused" { "ERR: add_parent refused (missing/self child; nothing changed)" } else { "" } }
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
        { ..model, outcome: "refused", stdio_reply: "ERR: unknown kind (try object/add_parent/collection/add_member/transclude)" }
    }
}

stdio_update : Model, Str -> Model
stdio_update = |model, raw_line| {
    # Canonicalize the command word (only) before it is taped in
    # last_payload/records/snapshot, so CHALLENGE/Challenge/challenge are
    # one command everywhere; argument case (ids, bodies) is preserved.
    canon = canonical_line(raw_line)
    base = { ..model, events: model.events + 1, last_payload: canon }
    apply_line_cmd(base, canon)
}

lower_ascii : Str -> Str
lower_ascii = |text| RocText.text_of(List.map(Str.to_utf8(text), |c| if c >= 65 and c <= 90 { c + 32 } else { c }))

canonical_line : Str -> Str
canonical_line = |raw| {
    bytes = Str.to_utf8(raw)
    len = List.len(bytes)
    i0 = skip_spaces(bytes, 0, len)
    i1 = skip_non_spaces(bytes, i0, len)
    if i0 >= len {
        ""
    } else {
        word = RocText.text_of(List.sublist(bytes, { start: i0, len: i1 - i0 }))
        rest = tail_after_first_space(raw)
        if rest == "" { lower_ascii(word) } else { "${lower_ascii(word)} ${rest}" }
    }
}

is_no_arg_command : Str -> Bool
is_no_arg_command = |name|
    name == "challenge" or name == "hint" or name == "next" or name == "restart" or name == "quit" or name == "list" or name == "graph-plan" or name == "reset" or name == "clear" or name == "help" or name == "usage"


stdio_view : Model -> Str
stdio_view = |model| Line.format_line(model.stdio_reply)

apply_line_cmd : Model, Str -> Model
apply_line_cmd = |model, raw_line| {
    cmd = Line.parse_line(canonical_line(raw_line))
    if cmd.command == "" {
        { ..model, stdio_reply: "ERR: empty command (try help)" }
    } else if is_no_arg_command(cmd.command) and (Line.arg(cmd, 0) ?? "") != "" {
        # Stray arguments must never be silently ignored: `reset junk`
        # wiping the graph or `next junk` banking a round would be a trap.
        { ..model, stdio_reply: "ERR: ${cmd.command} takes no arguments (nothing changed; try help)" }
    } else {
    match cmd.command {
        "quit" =>
            if model.game_status == "idle" {
                { ..model, outcome: "quit", stdio_reply: "BYE" }
            } else {
                quit_challenge(model)
            }
        "challenge" => start_challenge_cmd(model)
        "answer" =>
            if (Line.arg(cmd, 1) ?? "") != "" {
                { ..model, stdio_reply: "ERR: usage answer <count|id> (one answer only; no strike taken)" }
            } else {
                answer_challenge(model, Line.arg(cmd, 0) ?? "")
            }
        "hint" => hint_challenge(model)
        "next" => next_challenge(model)
        "restart" => restart_challenge(model)
        "object" => {
            rest = tail_after_first_space(cmd.raw)
            sp = RocText.split_first_word(rest)
            if sp.first == "" or sp.rest == "" {
                { ..model, stdio_reply: "ERR: usage object <id> <body>" }
            } else {
                m1 = upsert_object(model, sp.first, sp.first, sp.rest, "alice", "public", [])
                { ..m1, stdio_reply: "OBJECT_SAVED uri=id://${sp.first}" }
            }
        }
        "parent" => {
            cid = Line.arg(cmd, 0) ?? ""
            pid_str = Line.arg(cmd, 1) ?? ""
            if cid == "" or pid_str == "" or (Line.arg(cmd, 2) ?? "") != "" {
                { ..model, stdio_reply: "ERR: usage parent <child> <parent>" }
            } else if cid == pid_str {
                { ..model, outcome: "refused", stdio_reply: "ERR: parent refused: an object cannot be its own parent" }
            } else {
                match find_obj(model.objects, cid) {
                    Err(_) => { ..model, outcome: "refused", stdio_reply: "ERR: parent refused: no such child object ${cid} (create it with object first)" }
                    Ok(child) =>
                        if List.any(child.parents, |par| par == pid_str) {
                            { ..model, stdio_reply: "PARENT_ALREADY_LINKED child=${cid} parent=${pid_str} (nothing changed)" }
                        } else {
                            m1 = add_parent(model, cid, pid_str)
                            if List.any(model.objects, |o| o.id == pid_str) {
                                { ..m1, stdio_reply: "PARENT_LINKED child=${cid} parent=${pid_str} outcome=${m1.outcome}" }
                            } else {
                                { ..m1, stdio_reply: "PARENT_LINKED child=${cid} parent=${pid_str} outcome=${m1.outcome} (parent not created yet; graph-plan excludes the link until it exists and is public)" }
                            }
                        }
                }
            }
        }
        "collect" => {
            col_id = Line.arg(cmd, 0) ?? ""
            mem_id = Line.arg(cmd, 1) ?? ""
            if col_id == "" or mem_id == "" or (Line.arg(cmd, 2) ?? "") != "" {
                { ..model, stdio_reply: "ERR: usage collect <collection_id> <object_id>" }
            } else {
                m1 = add_collection_member(model, col_id, mem_id)
                if List.any(model.objects, |o| o.id == mem_id) {
                    { ..m1, stdio_reply: "COLLECTED col=${col_id} member=${mem_id}" }
                } else {
                    { ..m1, stdio_reply: "COLLECTED col=${col_id} member=${mem_id} (member not created yet; hidden from views until it exists and is public)" }
                }
            }
        }
        "transclude" => {
            mode = lower_ascii(Line.arg(cmd, 0) ?? "")
            tgt = Line.arg(cmd, 1) ?? ""
            if tgt == "" or (Line.arg(cmd, 2) ?? "") != "" {
                { ..model, stdio_reply: "ERR: usage transclude <live|snapshot> <target_id>" }
            } else if mode != "live" and mode != "snapshot" {
                { ..model, outcome: "refused", stdio_reply: "ERR: transclude mode must be live or snapshot, not ${mode} (nothing created)" }
            } else if !List.any(model.objects, |o| o.id == tgt) {
                { ..model, outcome: "refused", stdio_reply: "ERR: transclude refused: no such target object ${tgt} (create it with object first)" }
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
                stdio_reply: "GRAPH objects=${U64.to_str(List.len(List.keep_if(model.objects, |o| o.policy != "private")))} collections=${U64.to_str(List.len(model.collections))} transclusions=${U64.to_str(List.len(model.transclusions))}",
            }
        }
        "reset" => init(0)
        "clear" => init(0)
        "help" => { ..model, stdio_reply: help_for(model) }
        "usage" => { ..model, stdio_reply: help_for(model) }
        _ => { ..model, outcome: "refused", stdio_reply: "ERR: unknown_command ${cmd.command} (try help)" }
    }
    }
}

# The deck sends a button label verbatim as a command, so every token is
# an exact accepted command and the row is state-aware: no [next] while
# playing, no [answer]/[hint] once a round is finished, and the graph
# wipes [reset]/[clear] only appear while idle.
buttons_for : Model -> Str
buttons_for = |model|
    if model.game_status == "playing" {
        "Buttons: [object] [parent] [collect] [transclude] [graph-plan] [list] [challenge] [answer] [hint] [restart] [help] [usage] [quit]"
    } else if model.game_status == "won" or model.game_status == "lost" {
        "Buttons: [object] [parent] [collect] [transclude] [graph-plan] [list] [next] [restart] [help] [usage] [quit]"
    } else {
        "Buttons: [object] [parent] [collect] [transclude] [graph-plan] [list] [challenge] [reset] [clear] [help] [usage] [quit]"
    }

help_text : Str
help_text = "COMMANDS: object <id> <body> | parent <child> <parent> | collect <col> <obj> | transclude <live|snapshot> <target> | graph-plan | list | challenge | answer <count|id> | hint | next | restart | reset | clear | help | usage | quit | GOAL reach the round goal before 3 strikes; hint costs points (score first, shortfall is debt taken from future points, never free, max 3 per round, debt survives restart/retry/quit); next banks only after a win (after a loss it retries the round with rotated questions); restart replays the round keeping graph, banked score and debt, with rotated questions; reset/clear wipe everything"

help_for : Model -> Str
help_for = |model| "${help_text} | ${buttons_for(model)}"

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

hint_cost : Model -> U64
hint_cost = |model| 5 + round_bonus(model.game_round)

next_points : Model -> U64
next_points = |model| 10 + round_bonus(model.game_round) + 5 * model.game_streak

grade_text : Model -> Str
grade_text = |model|
    if model.game_status == "won" {
        if model.game_strikes == 0 and model.game_hints == 0 { "S (flawless, no hints)" } else if model.game_strikes <= 1 and model.game_hints <= 1 { "A" } else { "B" }
    } else if model.game_status == "lost" {
        "F (round lost; unbanked score forfeited on next/restart)"
    } else {
        "pending"
    }

goal_line : Model -> Str
goal_line = |model|
    if model.game_status == "playing" {
        "GOAL reach ${U64.to_str(model.game_goal)} pts in round ${U64.to_str(model.game_round)} before 3 strikes (score=${U64.to_str(model.game_score)} banked=${U64.to_str(model.game_banked)}; next correct +${U64.to_str(next_points(model))} pts, wrong = strike and streak reset)"
    } else if model.game_status == "won" {
        "GOAL round ${U64.to_str(model.game_round)} won at score=${U64.to_str(model.game_score)}/${U64.to_str(model.game_goal)} banked=${U64.to_str(model.game_banked)} | GRADE ${grade_text(model)} | next banks score into a harder round, restart replays this round, quit goes back"
    } else if model.game_status == "lost" {
        "GOAL round ${U64.to_str(model.game_round)} lost at score=${U64.to_str(model.game_score)}/${U64.to_str(model.game_goal)} banked=${U64.to_str(model.game_banked)} | GRADE ${grade_text(model)} | next retries this round (unbanked score forfeited), restart replays this round, quit goes back"
    } else {
        "GOAL start challenge: reach the round goal before 3 strikes; later rounds raise the goal, the numbers and the points"
    }

danger_line : Model -> Str
danger_line = |model|
    if model.game_status == "playing" and game_lives(model) == 1 {
        "DANGER one life left: one more wrong answer loses the round and its unbanked score"
    } else if model.game_status == "playing" {
        "DANGER ${U64.to_str(game_lives(model))} lives left; 3 strikes lose the round"
    } else {
        "DANGER none: no round in progress"
    }

hint_line : Model -> Str
hint_line = |model|
    if model.game_status == "playing" and model.game_hinted {
        "HINT shown for this question: ${hint_text(model)}"
    } else if model.game_status == "playing" and model.game_hints >= 3 {
        "HINT cap reached (${U64.to_str(model.game_hints)}/3 this round; no more hints until the next round)"
    } else if model.game_status == "playing" {
        "HINT available for ${U64.to_str(hint_cost(model))} pts (hint; paid from score first, any shortfall becomes debt taken from future points -- never free; hints used ${U64.to_str(model.game_hints)}/3, debt=${U64.to_str(model.game_debt)})"
    } else {
        "HINT available during a round for points (hint)"
    }

is_all_digits : Str -> Bool
is_all_digits = |text| text != "" and List.all(Str.to_utf8(text), |c| c >= 48 and c <= 57)

strip_leading_zeros : Str -> Str
strip_leading_zeros = |text| {
    bytes = Str.to_utf8(text)
    if List.len(bytes) > 1 and (List.first(bytes) ?? 0) == 48 {
        strip_leading_zeros(RocText.text_of(List.drop_first(bytes, 1)))
    } else {
        text
    }
}

# Canonical answer form: case-insensitive, optional id:// prefix, and
# leading zeros on counts (05 == 5), so formatting never takes a strike.
canonical_answer : Str -> Str
canonical_answer = |given| {
    lowered = lower_ascii(given)
    bare = if Str.starts_with(lowered, "id://") {
        RocText.text_of(List.drop_first(Str.to_utf8(lowered), 5))
    } else {
        lowered
    }
    if is_all_digits(bare) { strip_leading_zeros(bare) } else { bare }
}

answer_well_formed : Model, Str -> Bool
answer_well_formed = |model, canon|
    if question_kind(model) == 1 {
        canon != "" and !is_all_digits(canon)
    } else {
        is_all_digits(canon)
    }

mod_three : U64 -> U64
mod_three = |n| if n < 3 { n } else { mod_three(n - 3) }

third_of : U64 -> U64
third_of = |n| if n < 3 { 0 } else { 1 + third_of(n - 3) }

question_kind : Model -> U64
question_kind = |model| mod_three(model.game_step)

mod_small : U64, U64 -> U64
mod_small = |n, m| if n < m { n } else { mod_small(n - m, m) }

# Seed/attempt rotation: seed 0 + attempt 0 reproduces the legacy
# questions exactly; any other seed, and every restart/retry/quit
# (which bumps the attempt), shifts every question number so memorised
# answers and already-bought hints do not replay for free.
variant : Model -> U64
variant = |model| mod_small(model.game_seed + model.game_attempt, 7)

bump_attempt : U64 -> U64
bump_attempt = |attempt| if attempt >= 99 { 0 } else { attempt + 1 }

public_total : Model -> U64
public_total = |model| 6 + model.game_round + model.game_step + variant(model)

parent_key : Model -> U64
parent_key = |model| 2 + model.game_round + model.game_step + variant(model)

collection_members : Model -> U64
collection_members = |model| 5 + model.game_round + model.game_step + variant(model)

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
    "round=${U64.to_str(model.game_round)} goal=${U64.to_str(model.game_goal)} score=${U64.to_str(model.game_score)} banked=${U64.to_str(model.game_banked)} lives=${U64.to_str(game_lives(model))} streak=${U64.to_str(model.game_streak)} hints=${U64.to_str(model.game_hints)}/3 debt=${U64.to_str(model.game_debt)} status=${model.game_status}"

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
        game_hints: 0,
        outcome: "challenge",
    }
    { ..m1, stdio_reply: challenge_line(m1) }
}

start_challenge_cmd : Model -> Model
start_challenge_cmd = |model|
    if model.game_status == "playing" {
        { ..model, outcome: "challenge", stdio_reply: challenge_line(model) }
    } else if model.game_status == "won" or model.game_status == "lost" {
        { ..model, stdio_reply: "CHALLENGE_FINISHED ${challenge_summary(model)} | GRADE ${grade_text(model)} | ${goal_line(model)}" }
    } else {
        start_round(model, if model.game_round == 0 { 1 } else { model.game_round })
    }

answer_challenge : Model, Str -> Model
answer_challenge = |model, given|
    if model.game_status != "playing" {
        { ..model, stdio_reply: "ERR: no challenge in progress (challenge starts, next/restart after a finished round, quit goes back; no strike taken)" }
    } else if given == "" {
        { ..model, stdio_reply: "ERR: usage answer <count|id> (no strike taken)" }
    } else if !answer_well_formed(model, canonical_answer(given)) {
        { ..model, stdio_reply: "ERR: malformed answer ${given} for this question (reply with the form shown in the question; no strike taken, question unchanged) | ${challenge_line(model)}" }
    } else if canonical_answer(given) == expected_answer(model) {
        gross = next_points(model)
        debt_paid = if model.game_debt < gross { model.game_debt } else { gross }
        points = gross - debt_paid
        score2 = model.game_score + points
        m1 = {
            ..model,
            game_score: score2,
            game_debt: model.game_debt - debt_paid,
            game_streak: model.game_streak + 1,
            game_step: model.game_step + 1,
            game_hinted: Bool.False,
        }
        if score2 >= model.game_goal {
            m2 = { ..m1, game_status: "won", outcome: "challenge-won" }
            { ..m2, stdio_reply: "WIN ${challenge_summary(m2)} points=+${U64.to_str(points)} debt_paid=${U64.to_str(debt_paid)} GRADE ${grade_text(m2)} | next banks score into a harder round, restart replays this round (unbanked score forfeited), quit goes back" }
        } else {
            m2 = { ..m1, outcome: "challenge-correct" }
            { ..m2, stdio_reply: "CORRECT points=+${U64.to_str(points)} debt_paid=${U64.to_str(debt_paid)} debt=${U64.to_str(m2.game_debt)} | ${challenge_line(m2)}" }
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
            { ..m2, stdio_reply: "LOSE ${challenge_summary(m2)} strikes=${U64.to_str(strikes2)} GRADE ${grade_text(m2)} | next retries this round (unbanked score forfeited, banked kept), restart replays this round, quit goes back" }
        } else {
            m2 = { ..m1, outcome: "challenge-wrong" }
            { ..m2, stdio_reply: "WRONG strike=${U64.to_str(strikes2)} lives=${U64.to_str(game_lives(m2))} streak=0 | ${danger_line(m2)} | ${challenge_line(m2)}" }
        }
    }

hint_challenge : Model -> Model
hint_challenge = |model|
    if model.game_status != "playing" {
        { ..model, stdio_reply: "ERR: no challenge in progress (challenge starts a round; no charge)" }
    } else if model.game_hinted {
        { ..model, stdio_reply: "HINT already shown for this question (no extra cost) | ${hint_text(model)} | ${challenge_line(model)}" }
    } else if model.game_hints >= 3 {
        { ..model, stdio_reply: "ERR: hint cap reached (${U64.to_str(model.game_hints)}/3 this round; no charge, question unchanged) | ${challenge_line(model)}" }
    } else {
        # Never free and never floored away at score 0: pay what the
        # score covers now, record the rest as debt against future
        # points. Debt survives restart/retry/quit/next.
        cost = hint_cost(model)
        paid = if model.game_score < cost { model.game_score } else { cost }
        m1 = { ..model, game_score: model.game_score - paid, game_debt: model.game_debt + (cost - paid), game_hints: model.game_hints + 1, game_hinted: Bool.True, outcome: "challenge-hint" }
        { ..m1, stdio_reply: "HINT cost=${U64.to_str(cost)} paid=${U64.to_str(paid)} debt=${U64.to_str(m1.game_debt)} hints=${U64.to_str(m1.game_hints)}/3 score=${U64.to_str(m1.game_score)} | ${hint_text(model)} | ${challenge_line(m1)}" }
    }

next_challenge : Model -> Model
next_challenge = |model|
    if model.game_status == "won" {
        banked = model.game_banked + model.game_score
        rnd2 = if model.game_round >= 100 { 100 } else { model.game_round + 1 }
        m1 = start_round({ ..model, game_banked: banked }, rnd2)
        { ..m1, outcome: "challenge-next", stdio_reply: "NEXT banked=${U64.to_str(banked)} | ${goal_line(m1)} | ${challenge_line(m1)}" }
    } else if model.game_status == "lost" {
        m1 = start_round({ ..model, game_attempt: bump_attempt(model.game_attempt) }, if model.game_round == 0 { 1 } else { model.game_round })
        { ..m1, outcome: "challenge-retry", stdio_reply: "RETRY round=${U64.to_str(m1.game_round)} unbanked score forfeited banked=${U64.to_str(m1.game_banked)} debt=${U64.to_str(m1.game_debt)} kept, questions rotated | ${goal_line(m1)} | ${challenge_line(m1)}" }
    } else if model.game_status == "playing" {
        { ..model, stdio_reply: "ERR: next is available after winning or losing a challenge round (restart replays this round, quit goes back; nothing changed)" }
    } else {
        { ..model, stdio_reply: "ERR: no challenge round to advance (challenge starts one; nothing changed)" }
    }

restart_challenge : Model -> Model
restart_challenge = |model| {
    rnd = if model.game_round == 0 { 1 } else { model.game_round }
    m1 = start_round({ ..model, game_attempt: bump_attempt(model.game_attempt) }, rnd)
    { ..m1, outcome: "challenge-restart", stdio_reply: "RESTART round=${U64.to_str(rnd)} unbanked=${U64.to_str(model.game_score)} forfeited banked=${U64.to_str(model.game_banked)} kept, debt=${U64.to_str(model.game_debt)} kept, graph kept, questions rotated | ${goal_line(m1)} | ${challenge_line(m1)}" }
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
        game_hints: 0,
        game_attempt: bump_attempt(model.game_attempt),
        outcome: "challenge-quit",
    }
    { ..m1, stdio_reply: "CHALLENGE_QUIT back to core-graph round=${U64.to_str(m1.game_round)} banked=${U64.to_str(m1.game_banked)} debt=${U64.to_str(m1.game_debt)} kept (unbanked score cleared; challenge/restart replays the round with rotated questions, graph kept)" }
}

# --- Domain operations -----------------------------------------------------

upsert_object : Model, Str, Str, Str, Str, Str, List(Str) -> Model
upsert_object = |model, raw_id, title, body, owner, policy, parents| {
    oid = if raw_id == "" { "obj-${U64.to_str(List.len(model.objects) + 1)}" } else { raw_id }
    pol = policy_norm(policy)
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
    norm_kind = kind_norm(mode)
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

# Fail closed: only an explicit "public" (or an omitted policy, the
# legacy default) is public; "private" and any unknown policy string
# ("secret", "hidden", ...) are private, never silently public.
policy_norm : Str -> Str
policy_norm = |policy| {
    lowered = lower_ascii(policy)
    if lowered == "" or lowered == "public" { "public" } else { "private" }
}

# Fail closed likewise: only an explicit "live" tracks source edits;
# "snapshot" and any unknown kind stay pinned.
kind_norm : Str -> Str
kind_norm = |mode| if lower_ascii(mode) == "live" { "live" } else { "snapshot" }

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
        List.fold(dedupe_strs(child.parents), acc, |links, parent| {
            if List.len(links) <= 1024 and parent != child.id and List.any(visible, |o| o.id == parent) {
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

dedupe_strs : List(Str) -> List(Str)
dedupe_strs = |items| List.fold(items, [], |acc, item| if List.any(acc, |seen| seen == item) { acc } else { List.append(acc, item) })

# Parents of a public object that are themselves public and present:
# the only parents a non-owner view/records may name or count.
public_parents : List(GraphObj), GraphObj -> List(Str)
public_parents = |objects, obj|
    List.keep_if(obj.parents, |par| match find_obj(objects, par) {
        Ok(parent_obj) => parent_obj.policy != "private"
        Err(_) => Bool.False
    })

# --- Semantic UI view ------------------------------------------------------

view : Model -> Str
view = |model| {
    pub_objs = List.keep_if(model.objects, |o| o.policy != "private")
    obj_items = if List.is_empty(pub_objs) {
        [Ui.item_text("(no public graph objects)")]
    } else {
        List.map(pub_objs, |o| Ui.item_text("id://${o.id} (${o.title}) parents=${U64.to_str(List.len(public_parents(model.objects, o)))}"))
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
    } else if model.game_status == "won" {
        "Round won: next banks score into a harder round, restart replays this round, quit goes back."
    } else if model.game_status == "lost" {
        "Round lost: next retries this round (unbanked score forfeited), restart replays this round, quit goes back."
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
                        Ui.section("Graph Objects", [Ui.text("Type inspect followed by a content or object ID to preview public graph text."), Ui.list("unordered", obj_items)]),
                        Ui.section("Rummager Collections", [Ui.list("unordered", col_items)]),
                        Ui.section("Cobweb Transclusions", [Ui.list("unordered", tr_items)]),
                        Ui.section("Challenge", [
                            Ui.text("Challenge ${challenge_summary(model)}"),
                            Ui.text(challenge_prompt),
                            Ui.text(goal_line(model)),
                            Ui.text(danger_line(model)),
                            Ui.text(hint_line(model)),
                            Ui.text("GRADE ${grade_text(model)}"),
                            Ui.text(buttons_for(model)),
                        ]),
                    ],
                    List.append(reply_nodes, Ui.status_bar_text("core-graph", status_summary)),
                ),
            ),
        ]),
        [
            Ui.action("new_obj", "object", "New Object"),
            Ui.action("parent", "parent", "Parent"),
            Ui.action("collect", "collect", "Collect"),
            Ui.action("transclude", "transclude", "Transclude"),
            Ui.action("answer", "answer", "Answer"),
            Ui.action("clear", "clear", "Clear"),
            Ui.action("usage", "usage", "Usage"),
            Ui.action("reset", "reset", "Reset"),
            Ui.action("help", "help", "Help"),
            Ui.action("challenge", "challenge", "Challenge"),
            Ui.action("hint", "hint", "Hint"),
            Ui.action("next", "next", "Next"),
            Ui.action("restart", "restart", "Restart"),
            Ui.action("quit", "quit", "Quit"),
            Ui.action("list", "list", "List"),
            Ui.action("graph-plan", "graph-plan", "Graph Plan"),
        ],
    )
    Ui.render_json(doc)
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

# --- Records, Wants, Snapshot / Restore ------------------------------------

wants : Model -> Str
wants = |m| OptionalCap.filter_wants_caps(m.refused_caps, id_raw_wants(m))

id_raw_wants : Model -> Str
id_raw_wants = |model|
    if model.read_ref == "" { "{}" }
    else {
        doc = RocCap.graph_request(model.read_id, model.read_ref)
        RocCap.wants_json([], RocCap.from_pending(1, [doc]))
    }

records : Model -> Str
records = |model| {
    pub_objs = List.keep_if(model.objects, |o| o.policy != "private")
    o_j = Str.join_with(List.map(pub_objs, |o| encode_obj_public(model.objects, o)), ",")
    # Only the command word: a raw payload can carry a body that was
    # later made private, and records is a non-owner view.
    lp_word = (RocText.split_first_word(model.last_payload)).first
    c_j = Str.join_with(List.map(model.collections, |c| encode_col_public(model.objects, c)), ",")
    t_j = Str.join_with(List.map(model.transclusions, |tr| encode_tr_resolved(model.objects, tr)), ",")
    trefs = core_graph_transclude_refs(pub_objs)
    trefs_suffix = if List.is_empty(trefs) { "" } else { ",\"transclude_refs\":[${Str.join_with(List.map(trefs, Line.json_quote), ",")}]" }
    "{\"app_id\":\"core-graph\",\"events\":${U64.to_str(model.events)},\"last_participant\":${U64.to_str(model.last_participant)},\"last_payload\":${Line.json_quote(lp_word)},\"outcome\":${Line.json_quote(model.outcome)},\"objects\":[${o_j}],\"collections\":[${c_j}],\"transclusions\":[${t_j}]${trefs_suffix},\"score\":${U64.to_str(model.game_banked + model.game_score)},\"challenge\":{\"status\":${Line.json_quote(model.game_status)},\"round\":${U64.to_str(model.game_round)},\"goal\":${U64.to_str(model.game_goal)},\"score\":${U64.to_str(model.game_score)},\"banked\":${U64.to_str(model.game_banked)},\"lives\":${U64.to_str(game_lives(model))},\"streak\":${U64.to_str(model.game_streak)},\"strikes\":${U64.to_str(model.game_strikes)},\"hints\":${U64.to_str(model.game_hints)},\"debt\":${U64.to_str(model.game_debt)}}}"
}

encode_obj : GraphObj -> Str
encode_obj = |o| {
    pars = Str.join_with(List.map(o.parents, Line.json_quote), ",")
    "{\"id\":${Line.json_quote(o.id)},\"uri\":${Line.json_quote("id://${o.id}")},\"title\":${Line.json_quote(o.title)},\"body\":${Line.json_quote(o.body)},\"owner\":${Line.json_quote(o.owner)},\"policy\":${Line.json_quote(o.policy)},\"parents\":[${pars}]}"
}

# Records form of a public object: private/missing parents are neither
# named nor counted. (The snapshot keeps encode_obj raw; it is the
# owner's own state storage, not a view.)
encode_obj_public : List(GraphObj), GraphObj -> Str
encode_obj_public = |objects, o| {
    pars = Str.join_with(List.map(public_parents(objects, o), Line.json_quote), ",")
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
    extra = if model.game_seed == 0 and model.game_attempt == 0 and model.game_hints == 0 and model.game_debt == 0 {
        ""
    } else {
        ",\"game_seed\":${U64.to_str(model.game_seed)},\"game_attempt\":${U64.to_str(model.game_attempt)},\"game_hints\":${U64.to_str(model.game_hints)},\"game_debt\":${U64.to_str(model.game_debt)}"
    }
    pending = if model.read_ref == "" {
        ""
    } else {
        ",\"read_ref\":${Line.json_quote(model.read_ref)},\"read_id\":${Line.json_quote(model.read_id)}"
    }
    "{\"v\":\"CG1\"${pending},\"events\":${U64.to_str(model.events)},\"lp\":${U64.to_str(model.last_participant)},\"pl\":${Line.json_quote(model.last_payload)},\"outcome\":${Line.json_quote(model.outcome)},\"objects\":[${o_j}],\"collections\":[${c_j}],\"transclusions\":[${t_j}],\"game_status\":${Line.json_quote(model.game_status)},\"game_round\":${U64.to_str(model.game_round)},\"game_score\":${U64.to_str(model.game_score)},\"game_banked\":${U64.to_str(model.game_banked)},\"game_streak\":${U64.to_str(model.game_streak)},\"game_strikes\":${U64.to_str(model.game_strikes)},\"game_goal\":${U64.to_str(model.game_goal)},\"game_step\":${U64.to_str(model.game_step)},\"game_hinted\":${U64.to_str(hinted_no)}${extra}}"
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
                policy: policy_norm(RocJson.get_string_or(i, "policy", "")),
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
                kind: kind_norm(RocJson.get_string_or(i, "kind", "")),
                pinned_body: RocJson.get_string_or(i, "pinned_body", ""),
            })
            # Challenge fields are additive: legacy CG1 snapshots without
            # them restore to an idle, zeroed game. Tampered fields are
            # clamped to reachable states: unknown status -> idle, round
            # capped (goal/points arithmetic cannot overflow), goal always
            # recomputed from the round, playing score kept below the goal
            # (a win is only earned by answering), strikes/lives coherent.
            raw_status = lower_ascii(RocJson.get_string_or(doc, "game_status", ""))
            raw_round = RocJson.get_number_u64_or(doc, "game_round", 0)
            capped_round = if raw_round > 100 { 100 } else { raw_round }
            raw_strikes = RocJson.get_number_u64_or(doc, "game_strikes", 0)
            status2 = if raw_status == "playing" and raw_strikes >= 3 {
                "lost"
            } else if raw_status == "playing" or raw_status == "won" or raw_status == "lost" {
                raw_status
            } else {
                "idle"
            }
            round2 = if status2 != "idle" and capped_round == 0 { 1 } else { capped_round }
            goal2 = if status2 == "idle" { 0 } else { challenge_goal(round2) }
            raw_score = RocJson.get_number_u64_or(doc, "game_score", 0)
            score2 = if status2 == "playing" and goal2 > 0 and raw_score >= goal2 {
                goal2 - 1
            } else if (status2 == "won" or status2 == "lost") and raw_score > goal2 + 1000 {
                goal2 + 1000
            } else if status2 == "idle" {
                0
            } else {
                raw_score
            }
            raw_banked = RocJson.get_number_u64_or(doc, "game_banked", 0)
            banked2 = if raw_banked > 100000 { 100000 } else { raw_banked }
            raw_streak = RocJson.get_number_u64_or(doc, "game_streak", 0)
            streak2 = if status2 == "idle" { 0 } else if raw_streak > 1000 { 1000 } else { raw_streak }
            strikes2 = if status2 == "lost" { 3 } else if status2 == "idle" { 0 } else if raw_strikes > 2 { 2 } else { raw_strikes }
            raw_step = RocJson.get_number_u64_or(doc, "game_step", 0)
            step2 = if status2 == "idle" { 0 } else if raw_step > 999 { 999 } else { raw_step }
            hinted2 = if status2 == "playing" and RocJson.get_number_u64_or(doc, "game_hinted", 0) != 0 { Bool.True } else { Bool.False }
            raw_seed = RocJson.get_number_u64_or(doc, "game_seed", 0)
            seed2 = if raw_seed > 999 { 999 } else { raw_seed }
            raw_attempt = RocJson.get_number_u64_or(doc, "game_attempt", 0)
            attempt2 = if raw_attempt > 99 { 99 } else { raw_attempt }
            raw_hints = RocJson.get_number_u64_or(doc, "game_hints", 0)
            hints2 = if status2 == "idle" { 0 } else if raw_hints > 3 { 3 } else { raw_hints }
            raw_debt = RocJson.get_number_u64_or(doc, "game_debt", 0)
            debt2 = if raw_debt > 1500 { 1500 } else { raw_debt }
            ref = RocJson.get_string_or(doc, "read_ref", "")
            rid = RocJson.get_string_or(doc, "read_id", "")
            active = Graph.is_descriptor_id(ref) and Str.starts_with(rid, "read") and Str.count_utf8_bytes(rid) > 4 and Str.count_utf8_bytes(rid) <= 24 and List.all(List.drop_first(Str.to_utf8(rid), 4), |b| b >= 48 and b <= 57)
            {
                read_ref: if active { ref } else { "" },
                read_id: if active { rid } else { "" },
                objects: objs,
                collections: cols,
                transclusions: trs,
                events: RocJson.get_number_u64_or(doc, "events", 0),
                last_participant: RocJson.get_number_u64_or(doc, "lp", 0),
                last_payload: RocJson.get_string_or(doc, "pl", ""),
                outcome: RocJson.get_string_or(doc, "outcome", ""),
                stdio_reply: "READY core-graph",
                game_status: status2,
                game_round: round2,
                game_score: score2,
                game_banked: banked2,
                game_streak: streak2,
                game_strikes: strikes2,
                game_goal: goal2,
                game_step: step2,
                game_hinted: hinted2,
                game_seed: seed2,
                game_attempt: attempt2,
                game_hints: hints2,
                game_debt: debt2,
                refused_caps: [],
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
    if idx >= len { len } else if RocText.byte_at(bytes, idx) == 32 { skip_spaces(bytes, idx + 1, len) } else { idx }

skip_non_spaces : List(U8), U64, U64 -> U64
skip_non_spaces = |bytes, idx, len|
    if idx >= len { len } else if RocText.byte_at(bytes, idx) != 32 { skip_non_spaces(bytes, idx + 1, len) } else { idx }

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
    and Str.contains(view(won), buttons_for(won))
    and Str.contains(buttons_for(won), "[next]")
    and !Str.contains(buttons_for(won), "[answer]")
    and Str.contains(view(won), "GOAL round 1 won")
    and Str.contains(view(won), "GRADE S")
    and Str.contains(view(won), "\"challenge\"")
    and Str.contains(view(won), "\"hint\"")
    and Str.contains(view(won), "\"next\"")
    and Str.contains(records(won), "\"score\":70")
}

# Challenge lose: three wrong answers take three strikes and lose the
# round; next then retries the SAME round (a loss banks nothing and does
# not escalate difficulty -- deliberate change from bank-and-advance).
# Wrong answers must be well-formed for the question kind (count, id,
# count): a bare 999 on the id question is malformed and takes no strike.
expect {
    m1 = stdio_update(init(0), "challenge")
    m2 = stdio_update(m1, "answer 999")
    m3 = stdio_update(m2, "answer pine-5")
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
    and harder.game_round == 1
    and harder.game_goal == 50
    and harder.game_banked == 0
    and harder.game_score == 0
    and Str.contains(stdio_view(harder), "RETRY round=1")
    and Str.contains(view(lost), "GRADE F")
    and Str.contains(view(lost), "DANGER none")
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

# Case-insensitive commands/answers, hint at score 0 becomes debt
# (never free, taken from the next points), malformed and
# extra-argument refusals take no strike and change nothing.
expect {
    m0 = stdio_update(init(0), "OBJECT N1 Hello World")
    m1 = stdio_update(m0, "CHALLENGE")
    free_hint = stdio_update(m1, "HINT")
    m2 = stdio_update(free_hint, "Answer 05")
    m3 = stdio_update(m2, "ANSWER ID://OAK-4")
    malformed = stdio_update(m3, "answer banana")
    extra = stdio_update(m3, "answer 6 junk")
    reset_junk = stdio_update(m3, "RESET junk")
    bogus = stdio_update(m3, "bogus")
    empty = stdio_update(m3, "")
    List.len(m0.objects) == 1
    and m1.game_status == "playing"
    and free_hint.game_score == 0
    and free_hint.game_debt == 5
    and free_hint.game_hinted == Bool.True
    and Str.contains(stdio_view(free_hint), "HINT cost=5 paid=0 debt=5")
    and m2.game_score == 5
    and m2.game_debt == 0
    and m3.game_score == 20
    and malformed.game_strikes == 0
    and malformed.game_step == m3.game_step
    and Str.contains(stdio_view(malformed), "malformed answer")
    and extra.game_score == 20
    and extra.game_step == m3.game_step
    and reset_junk.game_status == "playing"
    and List.len(reset_junk.objects) == 1
    and Str.contains(stdio_view(reset_junk), "takes no arguments")
    and Str.contains(stdio_view(bogus), "unknown_command bogus")
    and Str.contains(stdio_view(empty), "empty command")
    and Str.contains(view(m1), buttons_for(m1))
    and !Str.contains(buttons_for(m1), "[next]")
    and !Str.contains(buttons_for(m1), "[reset]")
    and Str.contains(view(m1), "GOAL reach 50")
    and Str.contains(view(m1), "DANGER 3 lives")
    and Str.contains(view(m1), "HINT available for 5")
    and Str.contains(stdio_view(stdio_update(m1, "HELP")), "restart")
}

# A loss forfeits unbanked score on next; restart replays the round
# keeping graph and banked score, and restarting a win does not bank it.
# Retry (attempt 1) and restart (attempt 2) rotate the question numbers,
# so the memorised legacy answers (5/oak-4/6/7) no longer apply.
# As above, the id question (oak-4) needs a well-formed wrong id to take
# a strike; the following count questions take 999.
expect {
    m0 = stdio_update(init(0), "object n1 hello")
    m1 = stdio_update(m0, "challenge")
    m2 = stdio_update(m1, "answer 5")
    m3 = stdio_update(m2, "answer pine-5")
    m4 = stdio_update(m3, "answer 999")
    lost = stdio_update(m4, "answer 999")
    retried = stdio_update(lost, "next")
    scored = stdio_update(retried, "answer 6")
    restarted = stdio_update(scored, "restart")
    w1 = stdio_update(restarted, "answer 6")
    w2 = stdio_update(w1, "answer oak-6")
    w3 = stdio_update(w2, "answer 8")
    won = stdio_update(w3, "answer 8")
    replayed = stdio_update(won, "restart")
    lost.game_status == "lost"
    and lost.game_score == 10
    and retried.game_round == 1
    and retried.game_banked == 0
    and retried.game_score == 0
    and scored.game_score == 10
    and List.len(retried.objects) == 1
    and restarted.game_status == "playing"
    and restarted.game_round == 1
    and restarted.game_score == 0
    and restarted.game_banked == 0
    and List.len(restarted.objects) == 1
    and Str.contains(stdio_view(restarted), "RESTART round=1")
    and won.game_status == "won"
    and replayed.game_status == "playing"
    and replayed.game_banked == 0
    and replayed.game_score == 0
}

# Tampered snapshots are clamped to reachable states and a capitalized
# Private policy cannot leak through records; unknown status goes idle.
expect {
    tampered = "{\"v\":\"CG1\",\"events\":1,\"lp\":0,\"pl\":\"\",\"outcome\":\"\",\"objects\":[{\"id\":\"s1\",\"title\":\"SECRET-T\",\"body\":\"SECRET-B\",\"owner\":\"bob\",\"policy\":\"Private\",\"parents\":[]}],\"collections\":[],\"transclusions\":[],\"game_status\":\"playing\",\"game_round\":999999,\"game_score\":999999,\"game_banked\":999999,\"game_streak\":999999,\"game_strikes\":0,\"game_goal\":0,\"game_step\":999999,\"game_hinted\":1}"
    restored = restore(tampered)
    bogus = restore("{\"v\":\"CG1\",\"objects\":[],\"collections\":[],\"transclusions\":[],\"game_status\":\"champion\",\"game_round\":7,\"game_score\":500}")
    restored.game_status == "playing"
    and restored.game_round == 100
    and restored.game_goal == 3020
    and restored.game_score == 3019
    and restored.game_banked == 100000
    and restored.game_step == 999
    and !Str.contains(records(restored), "SECRET-T")
    and !Str.contains(records(restored), "SECRET-B")
    and bogus.game_status == "idle"
    and bogus.game_score == 0
    and bogus.game_goal == 0
}

# Buttons are verbatim and state-aware, and a full win can be played with
# button-label commands (challenge/hint/answer/next). A hint bought at
# score 0 is debt taken from the next points, and it costs the S grade.
expect {
    idle = init(0)
    playing = stdio_update(idle, "challenge")
    hinted = stdio_update(playing, "hint")
    a1 = stdio_update(hinted, "answer 5")
    a2 = stdio_update(a1, "answer oak-4")
    a3 = stdio_update(a2, "answer 6")
    won = stdio_update(a3, "answer 7")
    nxt = stdio_update(won, "next")
    buttons_for(idle) == "Buttons: [object] [parent] [collect] [transclude] [graph-plan] [list] [challenge] [reset] [clear] [help] [usage] [quit]"
    and buttons_for(playing) == "Buttons: [object] [parent] [collect] [transclude] [graph-plan] [list] [challenge] [answer] [hint] [restart] [help] [usage] [quit]"
    and buttons_for(won) == "Buttons: [object] [parent] [collect] [transclude] [graph-plan] [list] [next] [restart] [help] [usage] [quit]"
    and Str.contains(view(playing), buttons_for(playing))
    and hinted.game_debt == 5
    and a1.game_score == 5
    and a1.game_debt == 0
    and won.game_status == "won"
    and won.game_score == 65
    and Str.contains(stdio_view(won), "GRADE A")
    and nxt.game_round == 2
    and nxt.game_banked == 65
    and nxt.game_debt == 0
}

# Lose to completion with button commands: debt and the round survive
# next-retry and quit, but the questions rotate (attempt bumps), so the
# answers seen before the loss/quit do not replay. Hints cap at 3/round.
# A nonzero init seed rotates the opening question; seed 0 is legacy.
expect {
    m1 = stdio_update(init(0), "challenge")
    hinted = stdio_update(m1, "hint")
    w1 = stdio_update(hinted, "answer 999")
    w2 = stdio_update(w1, "answer pine-5")
    lost = stdio_update(w2, "answer 999")
    retried = stdio_update(lost, "next")
    quit_back = stdio_update(retried, "quit")
    again = stdio_update(quit_back, "challenge")
    capped1 = stdio_update(stdio_update(m1, "hint"), "answer 5")
    capped2 = stdio_update(stdio_update(capped1, "hint"), "answer oak-4")
    capped3 = stdio_update(stdio_update(capped2, "hint"), "answer 6")
    capped4 = stdio_update(capped3, "hint")
    seeded = stdio_update(init(3), "challenge")
    lost.game_status == "lost"
    and Str.contains(buttons_for(lost), "[next]")
    and !Str.contains(buttons_for(lost), "[answer]")
    and retried.game_status == "playing"
    and retried.game_round == 1
    and retried.game_debt == 5
    and expected_answer(retried) == "6"
    and quit_back.game_status == "idle"
    and quit_back.game_debt == 5
    and again.game_debt == 5
    and Str.contains(question_text(again), "9 objects")
    and capped3.game_hints == 3
    and capped4.game_hints == 3
    and capped4.game_score == capped3.game_score
    and Str.contains(stdio_view(capped4), "hint cap reached")
    and expected_answer(m1) == "5"
    and expected_answer(seeded) == "7"
}

# Private objects never leak into non-owner views: a public child's
# private/missing parents are neither named nor counted in view/records,
# stdio list counts public objects only, records last_payload carries
# only the command word (a body later made private stays out), unknown
# policy strings fail closed to private, and unknown transclusion kinds
# fail closed to pinned snapshot. The owner snapshot still round-trips
# the raw parent links.
expect {
    m0 = upsert_object(init(1), "priv-par", "SECRET-TITLE", "SECRET-BODY", "bob", "private", [])
    m1 = upsert_object(m0, "pub-child", "Child", "hello", "alice", "public", ["priv-par", "missing-par"])
    m2 = stdio_update(m1, "object n9 TOPSECRET-BODY")
    m3 = upsert_object(m2, "n9", "n9", "TOPSECRET-BODY", "alice", "secret", [])
    listed = stdio_update(m3, "list")
    m4 = add_transclusion(m3, "lnk-x", "root", "pub-child", "weird", "pinned text")
    m5 = upsert_object(m4, "pub-child", "Child", "changed", "alice", "public", ["priv-par", "missing-par"])
    slot = match List.get(m5.transclusions, 0) {
        Ok(tr) => resolve_slot(m5.objects, tr)
        Err(_) => { status: "", body: "" }
    }
    restored = restore(snapshot(m5))
    parent_cnt = match find_obj(restored.objects, "pub-child") {
        Ok(o) => List.len(o.parents)
        Err(_) => 0
    }
    !Str.contains(records(m3), "priv-par")
    and !Str.contains(records(m3), "SECRET-TITLE")
    and !Str.contains(records(m3), "SECRET-BODY")
    and !Str.contains(records(m3), "TOPSECRET-BODY")
    and Str.contains(records(m3), "\"last_payload\":\"object\"")
    and !Str.contains(view(m3), "priv-par")
    and Str.contains(view(m3), "parents=0")
    and Str.contains(stdio_view(listed), "GRAPH objects=1 ")
    and slot.body == "pinned text"
    and parent_cnt == 2
}

# New snapshot fields are additive: a default state encodes without them
# (byte-identical to the previous format), debt/hints round-trip, and
# tampered seed/attempt/hints/debt clamp to reachable values.
expect {
    hinted = stdio_update(stdio_update(init(0), "challenge"), "hint")
    round_tripped = restore(snapshot(hinted))
    tampered = restore("{\"v\":\"CG1\",\"objects\":[],\"collections\":[],\"transclusions\":[],\"game_status\":\"playing\",\"game_round\":1,\"game_seed\":999999,\"game_attempt\":999,\"game_hints\":99,\"game_debt\":999999}")
    !Str.contains(snapshot(init(0)), "game_seed")
    and Str.contains(snapshot(hinted), "\"game_debt\":5")
    and round_tripped.game_debt == 5
    and round_tripped.game_hints == 1
    and tampered.game_seed == 999
    and tampered.game_attempt == 99
    and tampered.game_hints == 3
    and tampered.game_debt == 1500
}

# A graph answer is host-only and never becomes a public graph object,
# a command, or a raw value in the public records.
expect {
    ref = "content/raw-blake3-256.0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
    asked = update(init(0), 1, "inspect ${ref}")
    reply = "{\"cap\":\"result\",\"id\":\"read1\",\"ok\":true,\"value\":{\"ref\":\"${ref}\",\"encoding\":\"utf8\",\"size\":7,\"data\":\"sunrise\"}}"
    resumed = restore(snapshot(asked))
    done = update(resumed, 0, reply)
    Str.contains(wants(asked), "graph.get") and wants(asked) == wants(resumed) and
        (update(asked, 2, reply)).outcome != "inspected" and
        (update(asked, 0, "{}")).read_ref == ref and
        Str.contains(view(done), "sunrise") and !Str.contains(records(done), "sunrise") and
        done.read_ref == "" and List.is_empty((update(done, 0, reply)).objects)
}

expect {
    ref = "content/raw-blake3-256.0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
    asked = update(init(0), 1, "inspect ${ref}")
    denied = update(asked, 0, "{\"cap\":\"result\",\"id\":\"read1\",\"ok\":false,\"error\":\"not_found\"}")
    (update(init(0), 1, "inspect bad")).read_ref == "" and
        denied.read_ref == "" and denied.outcome == "unavailable"
}

# --- Shared Primitives & Transclude integration -----------------------------

canonical_item_uri : Str -> Str
canonical_item_uri = |id| Primitives.canonical_uri("core-graph", "node", id)

expect {
    u = canonical_item_uri("n-1")
    u == "id.core-graph/v1:node:n-1"
        and Primitives.extract_refs("See [[note:index]]") == ["note:index"]
        and (match Transclude.parse_directives("@ref(target=\"${u}\")") { Ok(d) => List.len(d) == 1, Err(_) => Bool.False })
}

core_graph_transclude_refs : List(GraphObj) -> List(Str)
core_graph_transclude_refs = |objs|
    List.fold(objs, [], |acc, o| {
        match Transclude.parse_directives(o.body) {
            Ok(dirs) => List.concat(acc, List.map(dirs, |d| d.target))
            Err(_) => acc
        }
    })

expect Str.contains(records(stdio_init(0)), "\"app_id\":\"core-graph\"")

# OptionalCap runtime refusal degrades cleanly: refused cap is dropped from wants and app keeps working.
expect {
    base = init(1)
    refused = update(base, 1, "{\"cap\":\"result\",\"id\":\"graph.read\",\"ok\":false,\"error\":\"cap_denied\"}")
    after_help = update(refused, 1, "help")
    granted = update(refused, 1, "{\"cap\":\"result\",\"id\":\"graph.read\",\"ok\":true,\"value\":{}}")
    OptionalCap.is_refused(refused.refused_caps, "graph.read")
        and !Str.contains(wants(refused), "graph.read")
        and view(refused) != ""
        and view(after_help) != ""
        and !OptionalCap.is_refused(granted.refused_caps, "graph.read")
}
