import primitives.Primitives
import transclude.Transclude
import lib.RocNum
import lib.Line
import lib.RocJson
import lib.Ui
import lib.RocText

## Stable-ID Mind Map.
##
## Features:
## - Stable node IDs allowing distinct sibling nodes with identical labels
##   (e.g., `U` and `V` both initially named `"Archive"` under root `"R"`).
## - Cycle-rejecting reparenting (`refused-cycle` on self or descendant cycles,
##   leaving the tree unchanged) and non-mutating positions.
## - Persistent untyped cross-links (`{ from, to }`) across reparent and rename operations.
## - Indented outline + Semantic JSON v1 view and escape-free `roc-stdio` CLI.
## - Optional deterministic challenge rounds (`challenge`/`answer`/`hint`/`next`/
##   `restart`) asking node-count, parent, children, leaf, depth, and cross-link
##   questions about the current map. While a round is live the outline, the
##   semantic tree/counts, and map edits are locked so the map tools cannot act
##   as a free exact-answer oracle or move the answers mid-question.

Node : {
    id : Str,
    name : Str,
    parent : Str,
    x : U64,
    y : U64,
}

CrossLink : {
    from : Str,
    to : Str,
}

Model : {
    root : Str,
    nodes : List(Node),
    links : List(CrossLink),
    outcome : Str,
    stdio_reply : Str,
    challenge_state : Str,
    challenge_round : U64,
    challenge_score : U64,
    banked_score : U64,
    challenge_lives : U64,
    challenge_streak : U64,
    challenge_progress : U64,
    challenge_hint_used : Bool,
    challenge_hint_debt : U64,
    challenge_seed : U64,
    challenge_attempt : U64,
    challenge_finished : Bool,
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
    stdio_program = { init: stdio_init, update: stdio_update, view: stdio_view }
}

# The seed rotates the challenge question sequence (seeds 0 and 1 keep the
# legacy sequence, so existing snapshots and rounds are unchanged).
init : U64 -> Model
init = |seed| { ..initial, challenge_seed: seed }

stdio_init : U64 -> Model
stdio_init = |seed| { ..initial, challenge_seed: seed }

initial : Model
initial = {
    root: "R",
    nodes: [
        { id: "Q", name: "Projects", parent: "R", x: 0, y: 1 },
        { id: "R", name: "Root", parent: "", x: 1, y: 0 },
        { id: "U", name: "Archive", parent: "R", x: 2, y: 1 },
        { id: "V", name: "Archive", parent: "R", x: 3, y: 1 },
    ],
    links: [],
    outcome: "init",
    stdio_reply: "READY mind-map root=R nodes=4",
    challenge_state: "off",
    challenge_round: 1,
    challenge_score: 0,
    banked_score: 0,
    challenge_lives: 3,
    challenge_streak: 0,
    challenge_progress: 0,
    challenge_hint_used: Bool.False,
    challenge_hint_debt: 0,
    challenge_seed: 0,
    challenge_attempt: 0,
    challenge_finished: Bool.False,
}

# --- WASM / World update ---------------------------------------------------

update : Model, U64, Str -> Model
update = |model, pid, ev|
    if pid == 0 {
        model
    } else {
        match RocJson.decode(ev) {
            Err(_) => { ..model, outcome: "refused" }
            Ok(doc) => apply_json_cmd(model, doc)
        }
    }

apply_json_cmd : Model, RocJson -> Model
apply_json_cmd = |model, doc| {
    # Kinds are case-insensitive: "Challenge", "CHALLENGE", and "challenge"
    # are the same command (ids and names in the payload stay case-sensitive).
    kind = lower_ascii(RocJson.get_string_or(doc, "kind", ""))
    if kind == "addcrosslink" {
        add_link(model, RocJson.get_string_or(doc, "source", ""), RocJson.get_string_or(doc, "target", ""))
    } else if kind == "reparent" {
        reparent(model, RocJson.get_string_or(doc, "id", ""), RocJson.get_string_or(doc, "new_parent", ""))
    } else if kind == "rename" {
        rename_node(model, RocJson.get_string_or(doc, "id", ""), RocJson.get_string_or(doc, "name", ""))
    } else if kind == "addnode" {
        add_node(model, RocJson.get_string_or(doc, "id", ""), RocJson.get_string_or(doc, "name", ""), RocJson.get_string_or(doc, "parent", ""), u64_field(doc, "x"), u64_field(doc, "y"))
    } else if kind == "challenge" {
        start_challenge(model)
    } else if kind == "answer" {
        answer_challenge(model, json_answer_text(doc))
    } else if kind == "hint" {
        hint_challenge(model)
    } else if kind == "next" {
        next_challenge(model)
    } else if kind == "restart" {
        restart_challenge(model)
    } else if kind == "check" {
        if model.challenge_state == "playing" { { ..model, outcome: "challenge" } } else { { ..model, outcome: "refused" } }
    } else if kind == "quitchallenge" or kind == "quit_challenge" or kind == "quit" {
        quit_challenge(model)
    } else if kind == "outline" {
        if model.challenge_state == "off" { { ..model, outcome: "outline" } } else { { ..model, outcome: "refused" } }
    } else if kind == "help" or kind == "usage" {
        { ..model, outcome: "help" }
    } else if kind == "reset" or kind == "clear" {
        if model.challenge_state == "off" { reset_model(model) } else { { ..model, outcome: "refused" } }
    } else {
        { ..model, outcome: "refused" }
    }
}

# An answer may arrive as a string ("answer"/"value") or as a bare JSON
# number; anything else is empty and refused without a strike.
json_answer_text : RocJson -> Str
json_answer_text = |doc| {
    given = RocJson.get_string_or(doc, "answer", "")
    fallback = RocJson.get_string_or(doc, "value", "")
    if given != "" {
        given
    } else if fallback != "" {
        fallback
    } else match RocJson.as_number(RocJson.get_or_null(doc, "answer")) {
        Ok(text) => text
        Err(_) => match RocJson.as_number(RocJson.get_or_null(doc, "value")) {
            Ok(text) => text
            Err(_) => ""
        }
    }
}

# Map edits are locked while a challenge round is live or awaiting
# next/restart/quit, so answers cannot be moved mid-question.
add_link : Model, Str, Str -> Model
add_link = |model, source, target|
    if model.challenge_state == "off" and source != target and has_node(model.nodes, source) and has_node(model.nodes, target) and !has_link(model.links, source, target) {
        { ..model, links: List.append(model.links, { from: source, to: target }), outcome: "linked" }
    } else {
        { ..model, outcome: "refused" }
    }

reparent : Model, Str, Str -> Model
reparent = |model, id, new_parent|
    if model.challenge_state != "off" or id == model.root or !has_node(model.nodes, id) or !has_node(model.nodes, new_parent) {
        { ..model, outcome: "refused" }
    } else if reaches(model.nodes, new_parent, id, List.len(model.nodes) + 1) {
        { ..model, outcome: "refused-cycle" }
    } else {
        next_nodes = List.map(model.nodes, |n| if n.id == id { { ..n, parent: new_parent } } else { n })
        { ..model, nodes: next_nodes, outcome: "moved" }
    }

rename_node : Model, Str, Str -> Model
rename_node = |model, id, name|
    if model.challenge_state == "off" and has_node(model.nodes, id) and name != "" {
        next_nodes = List.map(model.nodes, |n| if n.id == id { { ..n, name: name } } else { n })
        { ..model, nodes: next_nodes, outcome: "renamed" }
    } else {
        { ..model, outcome: "refused" }
    }

add_node : Model, Str, Str, Str, U64, U64 -> Model
add_node = |model, id, name, parent, x, y|
    if model.challenge_state != "off" or id == "" or has_node(model.nodes, id) or !has_node(model.nodes, parent) {
        { ..model, outcome: "refused" }
    } else {
        node = { id: id, name: if name == "" { id } else { name }, parent: parent, x: x, y: y }
        { ..model, nodes: List.append(model.nodes, node), outcome: "added" }
    }

# Walks up parent chain from `start`; true iff `target` is reached (catches self & descendant cycles).
reaches : List(Node), Str, Str, U64 -> Bool
reaches = |nodes, start, target, fuel|
    if start == target {
        Bool.True
    } else if fuel == 0 or start == "" {
        Bool.False
    } else match find_node(nodes, start) {
        Ok(found) => reaches(nodes, found.parent, target, fuel - 1)
        Err(_) => Bool.False
    }

has_node : List(Node), Str -> Bool
has_node = |nodes, id| List.any(nodes, |n| n.id == id)

has_link : List(CrossLink), Str, Str -> Bool
has_link = |links, from, to| List.any(links, |l| l.from == from and l.to == to)

find_node : List(Node), Str -> Try(Node, [NotFound])
find_node = |nodes, id| match List.find_first(nodes, |n| n.id == id) {
    Ok(found) => Ok(found)
    Err(_) => Err(NotFound)
}

# --- Challenge game --------------------------------------------------------
#
# Deterministic rounds about the current map. Round N needs 3 + N correct
# answers (the goal); each correct answer scores 10*N + 5*streak points and
# extends the streak, each wrong answer is a strike (3 strikes lose the
# round). Questions rotate by seed, round, and progress through: node count,
# parent of a picked node, root children, leaves, depth of a picked node, and
# cross-link count, so later rounds ask a shifted, longer sequence for more
# points. A hint costs 5*N points, charged against the round score first
# and any remainder carried as hint debt against future correct answers, so
# a hint is never free even at score 0; debt survives quit/restart/retry.
# `next` after a win banks the round score and starts the harder next
# round; `next`/`restart` after a loss (or `restart` mid-round) retries the
# same round with the unbanked round score forfeited, so losing, quitting,
# or restarting can never bank points or replay an easier set for profit.
# `quit` mid-round or after a loss likewise forfeits the unbanked score but
# keeps the banked score, round, and hint debt; `quit` after a win banks
# and advances the round. The seed rotates the question sequence, and
# every retry (restart, next-after-loss, quit mid-round/after-loss)
# advances an attempt counter that rotates it again, so eliminated
# guesses and memorised sequences cannot be farmed on the retry.
# Winning round 1000 sets a finished flag: the richest round can never
# be replayed, and reset/clear preserve all progression (see reset_model).
# Grades run S (>=500) through F (0), all reachable in ordinary play.

goal_for_round : U64 -> U64
goal_for_round = |round| 3 + round

hint_cost : Model -> U64
hint_cost = |model| 5 * model.challenge_round

correct_gross : Model -> U64
correct_gross = |model| 10 * model.challenge_round + 5 * model.challenge_streak

correct_net : Model -> U64
correct_net = |model| {
    gross = correct_gross(model)
    if gross >= model.challenge_hint_debt { gross - model.challenge_hint_debt } else { 0 }
}

total_score : Model -> U64
total_score = |model| model.banked_score + model.challenge_score

grade_for_score : U64 -> Str
grade_for_score = |score|
    if score >= 500 {
        "S"
    } else if score >= 300 {
        "A"
    } else if score >= 150 {
        "B"
    } else if score >= 70 {
        "C"
    } else if score > 0 {
        "D"
    } else {
        "F"
    }

danger_line : Model -> Str
danger_line = |model|
    if model.challenge_state == "playing" and model.challenge_lives <= 1 {
        "DANGER: one strike left - the next wrong answer loses the round"
    } else if model.challenge_state == "playing" {
        "DANGER: ${U64.to_str(model.challenge_lives)} strikes left; a wrong answer resets the streak"
    } else if model.challenge_state == "lost" {
        "DANGER: round lost - retry this round with next or restart"
    } else {
        "DANGER: 3 strikes lose a round; hints cost points or hint debt"
    }

goal_line : Model -> Str
goal_line = |model| "GOAL: ${U64.to_str(goal_for_round(model.challenge_round))} correct answers in round ${U64.to_str(model.challenge_round)} (progress ${U64.to_str(model.challenge_progress)}/${U64.to_str(goal_for_round(model.challenge_round))})"

score_line : Model -> Str
score_line = |model| "SCORE: ${U64.to_str(total_score(model))} (banked ${U64.to_str(model.banked_score)} + round ${U64.to_str(model.challenge_score)}) grade ${grade_for_score(total_score(model))}"

# Verbatim, state-aware Buttons row: every entry is a complete command
# accepted as-is in the text box / terminal in exactly this state (no
# dead buttons, no capitalised labels, no argument placeholders).
buttons_line : Model -> Str
buttons_line = |model|
    if model.challenge_state == "playing" {
        "Buttons: hint | restart | check | quit | help"
    } else if model.challenge_state == "won" or model.challenge_state == "lost" {
        "Buttons: next | restart | check | quit | help"
    } else if model.challenge_finished {
        "Buttons: outline | check | reset | help | quit"
    } else {
        "Buttons: challenge | outline | check | reset | help | quit"
    }

challenge_summary : Model -> Str
challenge_summary = |model| "challenge state=${model.challenge_state} round=${U64.to_str(model.challenge_round)} goal=${U64.to_str(goal_for_round(model.challenge_round))} progress=${U64.to_str(model.challenge_progress)}/${U64.to_str(goal_for_round(model.challenge_round))} score=${U64.to_str(total_score(model))} banked=${U64.to_str(model.banked_score)} lives=${U64.to_str(model.challenge_lives)} streak=${U64.to_str(model.challenge_streak)} debt=${U64.to_str(model.challenge_hint_debt)} grade=${grade_for_score(total_score(model))}"

challenge_prompt : Model -> Str
challenge_prompt = |model|
    if model.challenge_state == "playing" {
        "question: ${challenge_question(model)} ${danger_line(model)}"
    } else if model.challenge_state == "won" {
        if model.challenge_round >= 1000 {
            "round won - champion; use next to bank and finish, restart to replay it (unbanked score forfeited), or quit to bank and go back"
        } else {
            "round won; use next for a harder round, restart to replay this round (unbanked score forfeited), or quit to bank and go back"
        }
    } else if model.challenge_state == "lost" {
        "round lost; use next or restart to retry this round (unbanked score forfeited), or quit to go back and retry it later"
    } else if model.challenge_finished {
        "champion - challenge complete; use outline, check, reset, help, or quit"
    } else {
        "use challenge to start round ${U64.to_str(model.challenge_round)}"
    }

seed_offset : Model -> U64
seed_offset = |model| if model.challenge_seed <= 1 { 0 } else { model.challenge_seed % 6 }

# Wider seed mix for the picked node (bounded, so a huge restored seed
# cannot overflow); seeds 0/1 keep the legacy picks exactly.
seed_mix : Model -> U64
seed_mix = |model| if model.challenge_seed <= 1 { 0 } else { model.challenge_seed % 1009 }

question_kind : Model -> U64
question_kind = |model| {
    offset = if model.challenge_round > 0 { model.challenge_round - 1 } else { 0 }
    (model.challenge_progress + offset + seed_offset(model) + model.challenge_attempt) % 6
}

picked_node : Model -> Node
picked_node = |model| {
    non_root = List.keep_if(model.nodes, |n| n.parent != "")
    pool = if List.is_empty(non_root) { model.nodes } else { non_root }
    if List.is_empty(pool) {
        { id: model.root, name: model.root, parent: "", x: 0, y: 0 }
    } else {
        idx = (model.challenge_round * 2 + model.challenge_progress + seed_mix(model) + model.challenge_attempt) % List.len(pool)
        List.get(pool, idx) ?? { id: model.root, name: model.root, parent: "", x: 0, y: 0 }
    }
}

children_count : Model, Str -> U64
children_count = |model, id| List.len(List.keep_if(model.nodes, |n| n.parent == id))

leaf_count : Model -> U64
leaf_count = |model| List.len(List.keep_if(model.nodes, |n| children_count(model, n.id) == 0))

depth_of : Model, Str -> U64
depth_of = |model, id| depth_walk(model.nodes, id, List.len(model.nodes) + 1, 0)

depth_walk : List(Node), Str, U64, U64 -> U64
depth_walk = |nodes, id, fuel, acc|
    if fuel == 0 {
        acc
    } else match find_node(nodes, id) {
        Err(_) => acc
        Ok(n) => if n.parent == "" { acc } else { depth_walk(nodes, n.parent, fuel - 1, acc + 1) }
    }

challenge_question : Model -> Str
challenge_question = |model| {
    kind = question_kind(model)
    picked = picked_node(model)
    if kind == 0 {
        "how many nodes are in the map? answer <number>"
    } else if kind == 1 {
        if picked.parent == "" {
            "what is the root node id? answer <id>"
        } else {
            "what is the parent id of node ${picked.id} (${picked.name})? answer <id>"
        }
    } else if kind == 2 {
        "how many children does root ${model.root} have? answer <number>"
    } else if kind == 3 {
        "how many leaf nodes (nodes with no children) are in the map? answer <number>"
    } else if kind == 4 {
        "what is the depth of node ${picked.id} (${picked.name}), with root at depth 0? answer <number>"
    } else {
        "how many cross-links are in the map? answer <number>"
    }
}

challenge_answer : Model -> Str
challenge_answer = |model| {
    kind = question_kind(model)
    picked = picked_node(model)
    if kind == 0 {
        U64.to_str(List.len(model.nodes))
    } else if kind == 1 {
        if picked.parent == "" { picked.id } else { picked.parent }
    } else if kind == 2 {
        U64.to_str(children_count(model, model.root))
    } else if kind == 3 {
        U64.to_str(leaf_count(model))
    } else if kind == 4 {
        U64.to_str(depth_of(model, picked.id))
    } else {
        U64.to_str(List.len(model.links))
    }
}

challenge_hint : Model -> Str
challenge_hint = |model| {
    kind = question_kind(model)
    picked = picked_node(model)
    if kind == 0 {
        "duplicate names are separate nodes; count root ${model.root} plus every branch under it, one per stable id"
    } else if kind == 1 {
        if picked.parent == "" {
            "the root is the one node with no parent; its id is the root= value in the status line"
        } else {
            "node ${picked.id} is at depth ${U64.to_str(depth_of(model, picked.id))}; its parent is the node one step closer to root ${model.root}"
        }
    } else if kind == 2 {
        children = List.keep_if(model.nodes, |n| n.parent == model.root)
        first = match List.get(children, 0) {
            Ok(n) => n.id
            Err(_) => "(none)"
        }
        "children of ${model.root} are exactly the nodes whose parent is ${model.root}; one of them is ${first}"
    } else if kind == 3 {
        first = List.get(model.nodes, 0) ?? picked
        verdict = if children_count(model, first.id) == 0 { "is a leaf" } else { "is not a leaf" }
        "a leaf has no children; for example node ${first.id} ${verdict}"
    } else if kind == 4 {
        if picked.parent == "" {
            "node ${picked.id} is the root itself"
        } else {
            "root depth is 0; count the parent steps from ${picked.id} up to root ${model.root}, one per level"
        }
    } else {
        "count only directed cross-links from the Cross-Links list, not parent tree edges"
    }
}

# Starting keeps the banked score, current round, carried streak, and any
# hint debt: quitting and restarting can never replay an easier set or shed
# a hint bill. A fresh model starts at round 1 with all of those at zero.
start_challenge : Model -> Model
start_challenge = |model|
    if model.challenge_state == "off" and !model.challenge_finished {
        {
            ..model,
            challenge_state: "playing",
            challenge_score: 0,
            challenge_lives: 3,
            challenge_progress: 0,
            challenge_hint_used: Bool.False,
            outcome: "challenge",
        }
    } else if model.challenge_state == "playing" {
        { ..model, outcome: "challenge" }
    } else {
        { ..model, outcome: "refused" }
    }

# Numeric answers compare by value (leading zeros are fine); a non-numeric
# reply to a numeric question is invalid input, refused without a strike.
# Id answers stay exact and case-sensitive, like node ids everywhere else.
answer_matches : Str, Str -> Bool
answer_matches = |given, expected|
    if is_digits(given) and is_digits(expected) {
        match (U64.from_str(given), U64.from_str(expected)) {
            (Ok(given_n), Ok(expected_n)) => given_n == expected_n
            _ => given == expected
        }
    } else {
        given == expected
    }

answer_challenge : Model, Str -> Model
answer_challenge = |model, given| {
    expected = challenge_answer(model)
    if model.challenge_state != "playing" or given == "" or (is_digits(expected) and !is_digits(given)) {
        { ..model, outcome: "refused" }
    } else if answer_matches(given, expected) {
        gross = correct_gross(model)
        progress = model.challenge_progress + 1
        won = progress >= goal_for_round(model.challenge_round)
        {
            ..model,
            challenge_state: if won { "won" } else { "playing" },
            challenge_score: model.challenge_score + correct_net(model),
            challenge_hint_debt: if gross >= model.challenge_hint_debt { 0 } else { model.challenge_hint_debt - gross },
            challenge_streak: model.challenge_streak + 1,
            challenge_progress: progress,
            challenge_hint_used: Bool.False,
            outcome: if won { "challenge-won" } else { "challenge-correct" },
        }
    } else {
        lives = if model.challenge_lives > 0 { model.challenge_lives - 1 } else { 0 }
        {
            ..model,
            challenge_state: if lives == 0 { "lost" } else { "playing" },
            challenge_lives: lives,
            challenge_streak: 0,
            outcome: if lives == 0 { "challenge-lost" } else { "challenge-wrong" },
        }
    }
}

hint_challenge : Model -> Model
hint_challenge = |model|
    if model.challenge_state != "playing" {
        { ..model, outcome: "refused" }
    } else if model.challenge_hint_used {
        { ..model, outcome: "challenge-hint" }
    } else {
        cost = hint_cost(model)
        {
            ..model,
            challenge_score: if model.challenge_score >= cost { model.challenge_score - cost } else { 0 },
            challenge_hint_debt: if model.challenge_score >= cost {
                model.challenge_hint_debt
            } else {
                model.challenge_hint_debt + (cost - model.challenge_score)
            },
            challenge_hint_used: Bool.True,
            outcome: "challenge-hint",
        }
    }

# Win: bank and escalate (round 1000 banks and finishes instead of
# replaying the richest round). Loss: retry the same round, unbanked score
# forfeited - losing never banks points or escalates difficulty/rewards.
next_challenge : Model -> Model
next_challenge = |model|
    if model.challenge_state == "won" {
        {
            ..model,
            challenge_state: if model.challenge_round >= 1000 { "off" } else { "playing" },
            challenge_finished: model.challenge_round >= 1000,
            challenge_round: if model.challenge_round < 1000 { model.challenge_round + 1 } else { model.challenge_round },
            challenge_score: 0,
            banked_score: model.banked_score + model.challenge_score,
            challenge_lives: 3,
            challenge_progress: 0,
            challenge_hint_used: Bool.False,
            outcome: "challenge-next",
        }
    } else if model.challenge_state == "lost" {
        {
            ..model,
            challenge_state: "playing",
            challenge_score: 0,
            challenge_lives: 3,
            challenge_streak: 0,
            challenge_progress: 0,
            challenge_hint_used: Bool.False,
            challenge_attempt: model.challenge_attempt + 1,
            outcome: "challenge-next",
        }
    } else {
        { ..model, outcome: "refused" }
    }

# Restart retries the current round from any live/finished state: unbanked
# score and streak are forfeited, banked score/round/hint debt are kept, so
# restart cannot refund a hint, resurrect a loss for profit, or farm a set.
restart_challenge : Model -> Model
restart_challenge = |model|
    if model.challenge_state == "off" {
        { ..model, outcome: "refused" }
    } else {
        {
            ..model,
            challenge_state: "playing",
            challenge_score: 0,
            challenge_lives: 3,
            challenge_streak: 0,
            challenge_progress: 0,
            challenge_hint_used: Bool.False,
            challenge_attempt: model.challenge_attempt + 1,
            outcome: "challenge-restart",
        }
    }

# Quit after a win banks and advances the round; quit mid-round or after a
# loss forfeits the unbanked score. Either way the banked score, round
# progression, and hint debt survive - quit never wipes progression and
# never lets the same easy set be banked twice.
quit_challenge : Model -> Model
quit_challenge = |model|
    if model.challenge_state == "off" {
        { ..model, outcome: "refused" }
    } else if model.challenge_state == "won" {
        {
            ..model,
            challenge_state: "off",
            challenge_round: if model.challenge_round < 1000 { model.challenge_round + 1 } else { model.challenge_round },
            challenge_score: 0,
            banked_score: model.banked_score + model.challenge_score,
            challenge_lives: 3,
            challenge_progress: 0,
            challenge_hint_used: Bool.False,
            challenge_finished: model.challenge_round >= 1000,
            outcome: "challenge-quit",
        }
    } else {
        {
            ..model,
            challenge_state: "off",
            challenge_score: 0,
            challenge_lives: 3,
            challenge_streak: 0,
            challenge_progress: 0,
            challenge_hint_used: Bool.False,
            challenge_attempt: model.challenge_attempt + 1,
            outcome: "challenge-quit",
        }
    }

# Reset/clear restore the initial map but preserve all challenge
# progression (banked score, round, streak, hint debt, attempt rotation,
# champion finish, seed): quit-then-reset can never wipe a hint bill,
# replay an easier round for bank, or resurrect a finished challenge.
reset_model : Model -> Model
reset_model = |model| {
    ..initial,
    challenge_seed: model.challenge_seed,
    challenge_round: model.challenge_round,
    banked_score: model.banked_score,
    challenge_streak: model.challenge_streak,
    challenge_hint_debt: model.challenge_hint_debt,
    challenge_attempt: model.challenge_attempt,
    challenge_finished: model.challenge_finished,
}

# --- Stdio update / view ---------------------------------------------------

# Command words are case-insensitive and arity is exact: extra words are a
# usage error with no state change (`reset now` never wipes, `answer 4 5`
# never scores, `quit now` never quits). Ids/names keep their case, and
# rename/add names may still contain spaces.
stdio_update : Model, Str -> Model
stdio_update = |model, raw_line| {
    cmd = Line.parse_line(raw_line)
    word = lower_ascii(cmd.command)
    words = word_count(cmd.raw)
    edit_note = if model.challenge_state != "off" { " (locked during challenge; quit first)" } else { "" }
    match word {
        "" => model
        "quit" =>
            if words != 1 {
                { ..model, stdio_reply: "ERR: usage quit" }
            } else if model.challenge_state == "off" {
                { ..model, stdio_reply: "BYE" }
            } else {
                m1 = quit_challenge(model)
                { ..m1, stdio_reply: "CHALLENGE quit ${challenge_summary(m1)} back to mind map" }
            }
        "challenge" =>
            if words != 1 {
                { ..model, stdio_reply: "ERR: usage challenge" }
            } else if model.challenge_state == "won" or model.challenge_state == "lost" {
                { ..model, stdio_reply: "ERR: round finished (use next, restart, or quit) ${challenge_summary(model)} ${challenge_prompt(model)}" }
            } else if model.challenge_finished {
                { ..model, stdio_reply: "ERR: challenge complete (champion) ${challenge_summary(model)} ${challenge_prompt(model)}" }
            } else {
                m1 = start_challenge(model)
                { ..m1, stdio_reply: "CHALLENGE ${challenge_summary(m1)} ${goal_line(m1)} ${challenge_prompt(m1)}" }
            }
        "answer" => {
            given = Line.arg(cmd, 0) ?? ""
            expected = challenge_answer(model)
            if words != 2 {
                { ..model, stdio_reply: "ERR: usage answer <id-or-number>" }
            } else if model.challenge_state != "playing" {
                { ..model, stdio_reply: "ERR: no_challenge (use challenge to start)" }
            } else if given == "" {
                { ..model, stdio_reply: "ERR: usage answer <id-or-number>" }
            } else if is_digits(expected) and !is_digits(given) {
                { ..model, stdio_reply: "ERR: usage answer <number> (no strike) ${challenge_summary(model)} ${challenge_prompt(model)}" }
            } else {
                correct = answer_matches(given, expected)
                points = if correct { correct_net(model) } else { 0 }
                m1 = answer_challenge(model, given)
                verdict = if m1.challenge_state == "won" {
                    "ANSWER correct +${U64.to_str(points)} WIN"
                } else if m1.challenge_state == "lost" {
                    "ANSWER wrong strike LOSE"
                } else if correct {
                    "ANSWER correct +${U64.to_str(points)}"
                } else {
                    "ANSWER wrong strike"
                }
                { ..m1, stdio_reply: "${verdict} ${challenge_summary(m1)} ${challenge_prompt(m1)}" }
            }
        }
        "hint" =>
            if words != 1 {
                { ..model, stdio_reply: "ERR: usage hint" }
            } else if model.challenge_state != "playing" {
                { ..model, stdio_reply: "ERR: no_challenge (use challenge to start)" }
            } else {
                cost = if model.challenge_hint_used { 0 } else { hint_cost(model) }
                clue = challenge_hint(model)
                m1 = hint_challenge(model)
                { ..m1, stdio_reply: "HINT cost=${U64.to_str(cost)} clue: ${clue} ${challenge_summary(m1)} ${challenge_prompt(m1)}" }
            }
        "next" =>
            if words != 1 {
                { ..model, stdio_reply: "ERR: usage next" }
            } else if model.challenge_state == "won" {
                m1 = next_challenge(model)
                { ..m1, stdio_reply: "NEXT harder round banked ${challenge_summary(m1)} ${goal_line(m1)} ${challenge_prompt(m1)}" }
            } else if model.challenge_state == "lost" {
                m1 = next_challenge(model)
                { ..m1, stdio_reply: "NEXT retry same round, unbanked score forfeited ${challenge_summary(m1)} ${goal_line(m1)} ${challenge_prompt(m1)}" }
            } else {
                { ..model, stdio_reply: "ERR: next only after win or lose" }
            }
        "restart" =>
            if words != 1 {
                { ..model, stdio_reply: "ERR: usage restart" }
            } else if model.challenge_state == "off" {
                { ..model, stdio_reply: "ERR: no_challenge (use challenge to start)" }
            } else {
                m1 = restart_challenge(model)
                { ..m1, stdio_reply: "RESTART same round, unbanked score forfeited ${challenge_summary(m1)} ${goal_line(m1)} ${challenge_prompt(m1)}" }
            }
        "check" =>
            if words != 1 {
                { ..model, stdio_reply: "ERR: usage check" }
            } else {
                { ..model, stdio_reply: "CHECK ${challenge_summary(model)} ${goal_line(model)} ${danger_line(model)} ${score_line(model)} Grade: ${grade_for_score(total_score(model))} ${challenge_prompt(model)}" }
            }
        "rename" => {
            rest = tail_after_first_space(cmd.raw)
            sp = RocText.split_first_word(rest)
            if words < 3 or sp.first == "" or sp.rest == "" {
                { ..model, stdio_reply: "ERR: usage rename <id> <name>" }
            } else {
                m1 = rename_node(model, sp.first, sp.rest)
                { ..m1, stdio_reply: "RENAME ${sp.first} outcome=${m1.outcome}${edit_note}" }
            }
        }
        "reparent" => {
            id = Line.arg(cmd, 0) ?? ""
            np = Line.arg(cmd, 1) ?? ""
            if words != 3 {
                { ..model, stdio_reply: "ERR: usage reparent <id> <parent>" }
            } else {
                m1 = reparent(model, id, np)
                { ..m1, stdio_reply: "REPARENT ${id} -> ${np} outcome=${m1.outcome}${edit_note}" }
            }
        }
        "link" => {
            src = Line.arg(cmd, 0) ?? ""
            dst = Line.arg(cmd, 1) ?? ""
            if words != 3 {
                { ..model, stdio_reply: "ERR: usage link <src> <dst>" }
            } else {
                m1 = add_link(model, src, dst)
                { ..m1, stdio_reply: "LINK ${src}->${dst} outcome=${m1.outcome}${edit_note}" }
            }
        }
        "add" => {
            rest = tail_after_first_space(cmd.raw)
            sp1 = RocText.split_first_word(rest)
            sp2 = RocText.split_first_word(sp1.rest)
            if words < 4 or sp1.first == "" or sp2.first == "" or sp2.rest == "" {
                { ..model, stdio_reply: "ERR: usage add <id> <parent> <name>" }
            } else {
                m1 = add_node(model, sp1.first, sp2.rest, sp2.first, List.len(model.nodes), 2)
                { ..m1, stdio_reply: "ADD ${sp1.first} outcome=${m1.outcome}${edit_note}" }
            }
        }
        "outline" =>
            if words != 1 {
                { ..model, stdio_reply: "ERR: usage outline" }
            } else if model.challenge_state != "off" {
                { ..model, stdio_reply: "ERR: outline hidden during challenge (it would give the answers away) ${challenge_summary(model)} ${challenge_prompt(model)}" }
            } else {
                lines = outline_lines(model.nodes, model.root, 0, 8)
                { ..model, stdio_reply: "OUTLINE ${Str.join_with(lines, " ; ")}" }
            }
        "reset" =>
            if words != 1 {
                { ..model, stdio_reply: "ERR: usage reset" }
            } else if model.challenge_state != "off" {
                { ..model, stdio_reply: "ERR: reset during challenge (quit or restart first) ${challenge_summary(model)}" }
            } else {
                reset_model(model)
            }
        "clear" =>
            if words != 1 {
                { ..model, stdio_reply: "ERR: usage clear" }
            } else if model.challenge_state != "off" {
                { ..model, stdio_reply: "ERR: clear during challenge (quit or restart first) ${challenge_summary(model)}" }
            } else {
                reset_model(model)
            }
        "help" =>
            if words != 1 {
                { ..model, stdio_reply: "ERR: usage help" }
            } else {
                { ..model, stdio_reply: help_text }
            }
        "usage" =>
            if words != 1 {
                { ..model, stdio_reply: "ERR: usage usage" }
            } else {
                { ..model, stdio_reply: help_text }
            }
        _ => { ..model, stdio_reply: "ERR: unknown_command" }
    }
}

help_text : Str
help_text = "COMMANDS: rename <id> <name> | reparent <id> <parent> | link <src> <dst> | add <id> <parent> <name> | outline | challenge | answer <id-or-number> | hint | next | restart | check | reset | clear | help | usage | quit"

stdio_view : Model -> Str
stdio_view = |model| Line.format_line(model.stdio_reply)

outline_lines : List(Node), Str, U64, U64 -> List(Str)
outline_lines = |nodes, cur_id, depth, fuel|
    if fuel == 0 {
        []
    } else match find_node(nodes, cur_id) {
        Err(_) => []
        Ok(n) => {
            pad = Str.join_with(List.repeat("  ", depth), "")
            head = ["${pad}${n.id}:${n.name}"]
            children = List.keep_if(nodes, |c| c.parent == cur_id)
            child_lines = List.fold(children, [], |acc, c| List.concat(acc, outline_lines(nodes, c.id, depth + 1, fuel - 1)))
            List.concat(head, child_lines)
        }
    }

# --- Semantic UI view ------------------------------------------------------

# While a challenge is live or awaiting next/restart/quit the outline,
# cross-links, and node/link counts are hidden: they are exact answers
# to most questions, including on a retry. The Buttons row and the UI
# action deck are state-aware and list only verbatim lowercase commands
# that work as-is in the text box / terminal in exactly this state.
view : Model -> Str
view = |model| {
    playing = model.challenge_state != "off"
    tree_items = if playing {
        [Ui.item_text("(outline hidden during challenge)")]
    } else {
        List.map(outline_lines(model.nodes, model.root, 0, 12), Ui.item_text)
    }
    link_items = if playing {
        [Ui.item_text("(cross-links hidden during challenge)")]
    } else if List.is_empty(model.links) {
        [Ui.item_text("(no cross-links)")]
    } else {
        List.map(model.links, |l| Ui.item_text("${l.from} -> ${l.to}"))
    }
    counts = if playing {
        "nodes=? links=?"
    } else {
        "nodes=${U64.to_str(List.len(model.nodes))} links=${U64.to_str(List.len(model.links))}"
    }
    actions = if model.challenge_state == "playing" {
        [
            Ui.action("hint", "hint", "hint"),
            Ui.action("restart", "restart", "restart"),
            Ui.action("check", "check", "check"),
            Ui.action("quit", "quit", "quit"),
            Ui.action("help", "help", "help"),
        ]
    } else if model.challenge_state == "won" or model.challenge_state == "lost" {
        [
            Ui.action("next", "next", "next"),
            Ui.action("restart", "restart", "restart"),
            Ui.action("check", "check", "check"),
            Ui.action("quit", "quit", "quit"),
            Ui.action("help", "help", "help"),
        ]
    } else if model.challenge_finished {
        [
            Ui.action("add", "addnode", "add"),
            Ui.action("link", "addcrosslink", "link"),
            Ui.action("outline", "outline", "outline"),
            Ui.action("check", "check", "check"),
            Ui.action("reset", "reset", "reset"),
            Ui.action("help", "help", "help"),
            Ui.action("quit", "quit", "quit"),
        ]
    } else {
        [
            Ui.action("add", "addnode", "add"),
            Ui.action("link", "addcrosslink", "link"),
            Ui.action("challenge", "challenge", "challenge"),
            Ui.action("outline", "outline", "outline"),
            Ui.action("check", "check", "check"),
            Ui.action("reset", "reset", "reset"),
            Ui.action("help", "help", "help"),
            Ui.action("quit", "quit", "quit"),
        ]
    }
    doc = Ui.doc(
        "Mind Map",
        Ui.document([
            Ui.page("Mind Map", [
                Ui.section("Outline", [Ui.list("unordered", tree_items)]),
                Ui.section("Cross-Links", [Ui.list("unordered", link_items)]),
                Ui.section("Challenge", [
                    Ui.list("unordered", [
                        Ui.item_text(buttons_line(model)),
                        Ui.item_text(goal_line(model)),
                        Ui.item_text(danger_line(model)),
                        Ui.item_text(score_line(model)),
                        Ui.item_text("Grade: ${grade_for_score(total_score(model))} (score ${U64.to_str(total_score(model))})"),
                        Ui.item_text(challenge_summary(model)),
                        Ui.item_text(challenge_prompt(model)),
                    ]),
                ]),
                Ui.status_bar_text(
                    "mind-map",
                    "root=${model.root} ${counts} outcome=${model.outcome} ${challenge_summary(model)}",
                ),
            ]),
        ]),
        actions,
    )
    Ui.render_json(doc)
}

layout : Model, U64, U64 -> Str
layout = |model, _width, _height| view(model)

# --- Records, Wants, Snapshot / Restore ------------------------------------

wants : Model -> Str
wants = |_model| "{}"

records : Model -> Str
records = |model| {
    base = encode_doc(model)
    trefs = mind_map_transclude_refs(model)
    if List.is_empty(trefs) {
        base
    } else {
        trefs_j = Str.join_with(List.map(trefs, Line.json_quote), ",")
        "${Str.drop_suffix(base, "}")},\"transclude_refs\":[${trefs_j}]}"
    }
}

snapshot : Model -> Str
snapshot = |model| encode_doc(model)

encode_doc : Model -> Str
encode_doc = |model| {
    nodes_j = Str.join_with(List.map(model.nodes, encode_node), ",")
    links_j = Str.join_with(List.map(model.links, encode_link), ",")
    hint_used_j = if model.challenge_hint_used { "true" } else { "false" }
    # Seeds 0/1 are the legacy sequence and encode byte-identically to the
    # previous snapshot format; only a rotating seed adds its segment.
    seed_j = if model.challenge_seed > 1 { ",\"challenge_seed\":${U64.to_str(model.challenge_seed)}" } else { "" }
    attempt_j = if model.challenge_attempt > 0 { ",\"challenge_attempt\":${U64.to_str(model.challenge_attempt)}" } else { "" }
    finished_j = if model.challenge_finished { ",\"challenge_finished\":true" } else { "" }
    "{\"root\":${Line.json_quote(model.root)},\"nodes\":[${nodes_j}],\"cross_links\":[${links_j}],\"outcome\":${Line.json_quote(model.outcome)},\"challenge_state\":${Line.json_quote(model.challenge_state)},\"challenge_round\":${U64.to_str(model.challenge_round)},\"score\":${U64.to_str(total_score(model))},\"challenge_score\":${U64.to_str(model.challenge_score)},\"banked_score\":${U64.to_str(model.banked_score)},\"lives\":${U64.to_str(model.challenge_lives)},\"streak\":${U64.to_str(model.challenge_streak)},\"challenge_progress\":${U64.to_str(model.challenge_progress)},\"challenge_hint_used\":${hint_used_j},\"challenge_hint_debt\":${U64.to_str(model.challenge_hint_debt)}${seed_j}${attempt_j}${finished_j}}"
}

encode_node : Node -> Str
encode_node = |n| {
    parent_j = if n.parent == "" { "null" } else { Line.json_quote(n.parent) }
    "{\"id\":${Line.json_quote(n.id)},\"name\":${Line.json_quote(n.name)},\"parent\":${parent_j},\"position\":[${U64.to_str(n.x)},${U64.to_str(n.y)}]}"
}

encode_link : CrossLink -> Str
encode_link = |l| "{\"from\":${Line.json_quote(l.from)},\"to\":${Line.json_quote(l.to)}}"

# Restore never trusts the typed snapshot: the stored "score" total is
# ignored and recomputed, cross-links must name real distinct nodes once,
# the outcome must be one this app emits, and the challenge fields are
# clamped to mutually consistent, plausibly-earned values (see
# normalize_challenge). Legacy snapshots without challenge fields still
# restore with the initial challenge defaults.
restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => initial
    Ok(doc) => {
        root_id = RocJson.get_string_or(doc, "root", "")
        nodes = List.map(RocJson.get_array_or(doc, "nodes", []), decode_node)
        if !valid_parent_tree(root_id, nodes) {
            initial
        } else {
            normalize_challenge({
                root: root_id,
                nodes: nodes,
                links: valid_links(nodes, List.map(RocJson.get_array_or(doc, "cross_links", []), decode_link)),
                outcome: valid_outcome(RocJson.get_string_or(doc, "outcome", "")),
                stdio_reply: "READY mind-map",
                challenge_state: decode_challenge_state(RocJson.get_string_or(doc, "challenge_state", "")),
                challenge_round: clamp_u64(u64_field_or(doc, "challenge_round", 1), 1, 1000),
                challenge_score: clamp_u64(u64_field_or(doc, "challenge_score", 0), 0, 1000000000000),
                banked_score: clamp_u64(u64_field_or(doc, "banked_score", 0), 0, 1000000000000),
                challenge_lives: clamp_u64(u64_field_or(doc, "lives", 3), 0, 1000),
                challenge_streak: clamp_u64(u64_field_or(doc, "streak", 0), 0, 1000000),
                challenge_progress: clamp_u64(u64_field_or(doc, "challenge_progress", 0), 0, 1000000),
                challenge_hint_used: RocJson.get_bool_or(doc, "challenge_hint_used", Bool.False),
                challenge_hint_debt: clamp_u64(u64_field_or(doc, "challenge_hint_debt", 0), 0, 1000000),
                challenge_seed: u64_field_or(doc, "challenge_seed", 0),
                challenge_attempt: clamp_u64(u64_field_or(doc, "challenge_attempt", 0), 0, 1000000),
                challenge_finished: RocJson.get_bool_or(doc, "challenge_finished", Bool.False),
            })
        }
    }
}

valid_links : List(Node), List(CrossLink) -> List(CrossLink)
valid_links = |nodes, links|
    List.fold(links, [], |acc, link|
        if link.from != link.to and has_node(nodes, link.from) and has_node(nodes, link.to) and !has_link(acc, link.from, link.to) {
            List.append(acc, link)
        } else {
            acc
        }
    )

valid_outcome : Str -> Str
valid_outcome = |outcome|
    if outcome == "init" or outcome == "linked" or outcome == "moved" or outcome == "renamed" or outcome == "added" or outcome == "refused" or outcome == "refused-cycle" or outcome == "challenge" or outcome == "challenge-correct" or outcome == "challenge-wrong" or outcome == "challenge-won" or outcome == "challenge-lost" or outcome == "challenge-hint" or outcome == "challenge-next" or outcome == "challenge-restart" or outcome == "challenge-quit" or outcome == "outline" or outcome == "help" {
        outcome
    } else {
        "init"
    }

# Longest streak earnable by this point: every goal before this round,
# plus this round's progress.
streak_cap : U64, U64 -> U64
streak_cap = |round, progress|
    if round <= 1 {
        progress
    } else {
        progress + 3 * (round - 1) + ((round - 1) * round) / 2
    }

# Exact maximum round score: the entering streak can be at most every
# goal before this round, and each correct answer then adds 10*round
# plus 5 per streak step (hint debt only ever lowers the total).
max_round_score : U64, U64 -> U64
max_round_score = |round, progress| {
    entering = streak_cap(round, 0)
    triangular = if progress <= 1 { 0 } else { (progress * (progress - 1)) / 2 }
    progress * 10 * round + 5 * (progress * entering + triangular)
}

# Banked points are exactly the won rounds before this one. Round 1
# allows one won round's worth only while idle, for legacy snapshots
# that banked on quit without advancing the round.
banked_cap : U64, Str -> U64
banked_cap = |round, state|
    if round <= 1 {
        if state == "off" { max_round_score(1, goal_for_round(1)) } else { 0 }
    } else {
        sum_banked(1, round, 0)
    }

sum_banked : U64, U64, U64 -> U64
sum_banked = |round, upto, acc|
    if round >= upto {
        acc
    } else {
        sum_banked(round + 1, upto, acc + max_round_score(round, goal_for_round(round)))
    }

# Force the challenge fields into a state the game can actually reach:
# progress is capped at the goal, a live round at the goal is won, a live
# round with no lives is lost (streak cleared), a lost round has no lives
# or streak, an idle model carries no round score/progress, hint debt is
# at most one hint's cost, and score/banked/streak are capped at what the
# round and progress could have earned.
normalize_challenge : Model -> Model
normalize_challenge = |model| {
    goal = goal_for_round(model.challenge_round)
    progress = RocNum.min_u64(model.challenge_progress, goal)
    state = if model.challenge_state == "playing" and progress >= goal {
        "won"
    } else if model.challenge_state == "playing" and model.challenge_lives == 0 {
        "lost"
    } else {
        model.challenge_state
    }
    kept_progress = if state == "off" {
        0
    } else if state == "won" {
        goal
    } else if state == "lost" and progress >= goal {
        goal - 1
    } else {
        progress
    }
    streak = if state == "lost" {
        0
    } else {
        RocNum.min_u64(model.challenge_streak, streak_cap(model.challenge_round, kept_progress))
    }
    lives = if state == "lost" {
        0
    } else if state == "off" {
        3
    } else {
        clamp_u64(model.challenge_lives, 1, 3)
    }
    {
        ..model,
        challenge_state: state,
        challenge_score: if state == "off" { 0 } else { RocNum.min_u64(model.challenge_score, max_round_score(model.challenge_round, kept_progress)) },
        banked_score: RocNum.min_u64(model.banked_score, banked_cap(model.challenge_round, state)),
        challenge_lives: lives,
        challenge_streak: streak,
        challenge_progress: kept_progress,
        challenge_hint_used: if state == "playing" { model.challenge_hint_used } else { Bool.False },
        challenge_hint_debt: RocNum.min_u64(model.challenge_hint_debt, hint_cost(model)),
        challenge_finished: model.challenge_finished and state == "off" and model.challenge_round >= 1000,
    }
}

# Index stable IDs once. A compact per-index flag list avoids hashing the
# same string IDs again to remember which ancestors have been checked.
valid_parent_tree : Str, List(Node) -> Bool
valid_parent_tree = |root_id, nodes| {
    indices = Dict.from_list(List.map_with_index(nodes, |node, idx| (node.id, idx)))
    if root_id == "" or Dict.len(indices) != List.len(nodes) or Dict.contains(indices, "") {
        Bool.False
    } else match Dict.get(indices, root_id) {
        Err(_) => Bool.False
        Ok(root_idx) => match List.get(nodes, root_idx) {
            Err(_) => Bool.False
            Ok(root_node) =>
                if root_node.parent != "" {
                    Bool.False
                } else {
                    flags = List.repeat(0.U8, List.len(nodes))
                    marked = List.set(flags, root_idx, 1.U8) ?? flags
                    validate_tree_indices(nodes, indices, 0, marked)
                }
        }
    }
}

validate_tree_indices : List(Node), Dict(Str, U64), U64, List(U8) -> Bool
validate_tree_indices = |nodes, indices, idx, flags|
    match List.get(nodes, idx) {
        Err(_) => Bool.True
        Ok(node) =>
            if (List.get(flags, idx) ?? 0.U8) == 1.U8 {
                validate_tree_indices(nodes, indices, idx + 1, flags)
            } else match confirm_index_chain(nodes, indices, node.parent, List.len(nodes), [idx], flags) {
                Err(_) => Bool.False
                Ok(next) => validate_tree_indices(nodes, indices, idx + 1, next)
            }
    }

# Each new edge on a valid tree is visited once, never revisiting a
# confirmed ancestor. Fuel bounds the walk for malformed cycles.
confirm_index_chain : List(Node), Dict(Str, U64), Str, U64, List(U64), List(U8) -> Try(List(U8), {})
confirm_index_chain = |nodes, indices, parent, fuel, path, flags|
    if fuel == 0 or parent == "" {
        Err({})
    } else match Dict.get(indices, parent) {
        Err(_) => Err({})
        Ok(idx) =>
            if (List.get(flags, idx) ?? 0.U8) == 1.U8 {
                Ok(List.fold(path, flags, |acc, member| List.set(acc, member, 1.U8) ?? acc))
            } else match List.get(nodes, idx) {
                Err(_) => Err({})
                Ok(node) => confirm_index_chain(nodes, indices, node.parent, fuel - 1, List.append(path, idx), flags)
            }
    }

decode_node : RocJson -> Node
decode_node = |item|
    match item {
        RocJson.Object(fields) =>
            match (List.get(fields, 0), List.get(fields, 1), List.get(fields, 2), List.get(fields, 3)) {
                (Ok(id), Ok(name), Ok(parent), Ok(pos)) =>
                    if id.key == "id" and name.key == "name" and parent.key == "parent" and pos.key == "position" {
                        decode_node_fields(id.value, name.value, parent.value, pos.value)
                    } else {
                        decode_node_named(item)
                    }
                _ => decode_node_named(item)
            }
        _ => decode_node_named(item)
    }

# Ordinary snapshots use the exact writer order. For reordered objects
# retain the existing named lookup, including its first-value semantics.
decode_node_named : RocJson -> Node
decode_node_named = |item|
    decode_node_fields(RocJson.get_or_null(item, "id"), RocJson.get_or_null(item, "name"), RocJson.get_or_null(item, "parent"), RocJson.get_or_null(item, "position"))

decode_node_fields : RocJson, RocJson, RocJson, RocJson -> Node
decode_node_fields = |id, name, parent, position| {
    pos = match position {
        RocJson.Array(items) => items
        _ => []
    }
    id_text = node_text(id)
    name_text = node_text(name)
    {
        id: id_text,
        name: if name_text == "" { id_text } else { name_text },
        parent: node_text(parent),
        x: clamp_u64(as_u64(List.get(pos, 0) ?? RocJson.Null), 0, 100000),
        y: clamp_u64(as_u64(List.get(pos, 1) ?? RocJson.Null), 0, 100000),
    }
}

node_text : RocJson -> Str
node_text = |value| match value {
    RocJson.String(text) => text
    _ => ""
}

decode_link : RocJson -> CrossLink
decode_link = |item| { from: RocJson.get_string_or(item, "from", ""), to: RocJson.get_string_or(item, "to", "") }

# --- Shared helpers --------------------------------------------------------

as_u64 : RocJson -> U64
as_u64 = |val| match RocJson.as_number(val) {
    Ok(s) => match U64.from_str(s) {
        Ok(n) => n
        Err(_) => 0
    }
    Err(_) => 0
}

u64_field : RocJson, Str -> U64
u64_field = |val, key| as_u64(RocJson.get_or_null(val, key))

# Legacy snapshots predate the challenge fields; missing keys take the
# initial challenge defaults instead of zero.
u64_field_or : RocJson, Str, U64 -> U64
u64_field_or = |val, key, fallback| match RocJson.get_or_null(val, key) {
    RocJson.Null => fallback
    other => as_u64(other)
}

clamp_u64 : U64, U64, U64 -> U64
clamp_u64 = |value, low, high|
    if value < low { low } else if value > high { high } else { value }

decode_challenge_state : Str -> Str
decode_challenge_state = |state|
    if state == "playing" or state == "won" or state == "lost" { state } else { "off" }

lower_ascii : Str -> Str
lower_ascii = |s| RocText.text_of(List.map(Str.to_utf8(s), |b| if b >= 65 and b <= 90 { b + 32 } else { b }))

is_digits : Str -> Bool
is_digits = |s| {
    bytes = Str.to_utf8(s)
    s != "" and digits_bytes(bytes, 0, List.len(bytes))
}

digits_bytes : List(U8), U64, U64 -> Bool
digits_bytes = |bytes, idx, len|
    if idx >= len {
        Bool.True
    } else {
        byte = RocText.byte_at(bytes, idx)
        byte >= 48 and byte <= 57 and digits_bytes(bytes, idx + 1, len)
    }

word_count : Str -> U64
word_count = |s| {
    bytes = Str.to_utf8(s)
    count_words(bytes, 0, List.len(bytes), Bool.False, 0)
}

count_words : List(U8), U64, U64, Bool, U64 -> U64
count_words = |bytes, idx, len, in_word, acc|
    if idx >= len {
        acc
    } else if RocText.byte_at(bytes, idx) == 32 {
        count_words(bytes, idx + 1, len, Bool.False, acc)
    } else if in_word {
        count_words(bytes, idx + 1, len, Bool.True, acc)
    } else {
        count_words(bytes, idx + 1, len, Bool.True, acc + 1)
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
    m0 = init(1)
    m1 = update(m0, 1, "{\"kind\":\"AddCrossLink\",\"source\":\"U\",\"target\":\"V\",\"event\":\"l1\"}")
    m2 = update(m1, 1, "{\"kind\":\"Reparent\",\"id\":\"U\",\"new_parent\":\"Q\",\"event\":\"p1\"}")
    m3 = update(m2, 1, "{\"kind\":\"Rename\",\"id\":\"U\",\"name\":\"Inbox\",\"event\":\"r1\"}")
    u_ok = match find_node(m3.nodes, "U") {
        Ok(n) => n.name == "Inbox" and n.parent == "Q"
        Err(_) => Bool.False
    }
    v_ok = match find_node(m3.nodes, "V") {
        Ok(n) => n.name == "Archive" and n.parent == "R"
        Err(_) => Bool.False
    }
    m1.outcome == "linked" and m2.outcome == "moved" and m3.outcome == "renamed" and u_ok and v_ok and List.len(m3.links) == 1
}

expect {
    m1 = update(init(1), 1, "{\"kind\":\"Reparent\",\"id\":\"U\",\"new_parent\":\"Q\"}")
    cyc_desc = update(m1, 1, "{\"kind\":\"Reparent\",\"id\":\"Q\",\"new_parent\":\"U\"}")
    cyc_self = update(m1, 1, "{\"kind\":\"Reparent\",\"id\":\"U\",\"new_parent\":\"U\"}")
    missing = update(m1, 1, "{\"kind\":\"Reparent\",\"id\":\"Z\",\"new_parent\":\"R\"}")
    cyc_desc.outcome == "refused-cycle" and cyc_self.outcome == "refused-cycle" and missing.outcome == "refused"
}

expect {
    m1 = update(init(1), 1, "{\"kind\":\"AddCrossLink\",\"source\":\"U\",\"target\":\"V\"}")
    restored = restore(snapshot(m1))
    List.len(restored.links) == 1 and restore("invalid").root == "R"
}

expect {
    linked = update(init(1), 1, "{\"kind\":\"AddCrossLink\",\"source\":\"U\",\"target\":\"V\"}")
    moved = update(linked, 1, "{\"kind\":\"Reparent\",\"id\":\"U\",\"new_parent\":\"Q\"}")
    good = restore(snapshot(moved))
    cycle_nodes = List.map(moved.nodes, |n| if n.id == "Q" { { ..n, parent: "U" } } else { n })
    orphan_nodes = List.map(moved.nodes, |n| if n.id == "V" { { ..n, parent: "missing" } } else { n })
    duplicate_nodes = List.concat(moved.nodes, moved.nodes)
    good.nodes == moved.nodes
    and good.links == moved.links
    and restore(snapshot({ ..moved, nodes: cycle_nodes })) == initial
    and restore(snapshot({ ..moved, nodes: orphan_nodes })) == initial
    and restore(snapshot({ ..moved, nodes: duplicate_nodes })) == initial
    and restore(snapshot({ ..moved, root: "missing" })) == initial
}

# Ordinary edits can build much deeper trees than the clipped outline.
# Assert the full serialized tree restores, independently of node order.
expect {
    descendants = List.map_with_index(List.repeat("branch", 512), |name, idx| {
        id: "D${U64.to_str(idx + 1)}",
        name: name,
        parent: if idx == 0 { "R" } else { "D${U64.to_str(idx)}" },
        x: 0,
        y: idx + 1,
    })
    root = { id: "R", name: "Root", parent: "", x: 0, y: 0 }
    root_first = { ..initial, nodes: List.concat([root], descendants) }
    reversed = List.fold(root_first.nodes, [], |acc, node| List.concat([node], acc))
    leaf_first = { ..initial, nodes: reversed }
    restore(snapshot(root_first)).nodes == root_first.nodes
    and restore(snapshot(leaf_first)).nodes == leaf_first.nodes
}

# Snapshots from JSON tools may reorder keys; keep the legacy named path.
expect {
    normal = restore("{\"root\":\"R\",\"nodes\":[{\"id\":\"R\",\"name\":\"root\",\"parent\":null,\"position\":[1,2]}]}")
    reordered = restore("{\"root\":\"R\",\"nodes\":[{\"position\":[1,2],\"parent\":null,\"name\":\"root\",\"id\":\"R\"}]}")
    List.len(normal.nodes) == 1 and reordered.nodes == normal.nodes
}

# Interactive help/usage enumerate real commands, reset/clear return initial state, invalid command reports error.
expect {
    m1 = stdio_update(stdio_update(init(0), "add X R Branch"), "link Q X")
    helped = stdio_update(m1, "help")
    used = stdio_update(m1, "usage")
    bad = stdio_update(m1, "bogus")
    Str.starts_with(stdio_view(helped), "COMMANDS:")
    and Str.contains(stdio_view(helped), "add <id> <parent> <name>")
    and Str.contains(stdio_view(helped), "reset")
    and Str.contains(stdio_view(helped), "clear")
    and stdio_view(used) == stdio_view(helped)
    and List.len(helped.nodes) == 5
    and stdio_update(m1, "reset") == init(0)
    and stdio_update(m1, "clear") == init(0)
    and Str.starts_with(stdio_view(bad), "ERR:")
}

# Challenge win to completion, twice: round 1 goal is 4 correct answers
# (node count 4, parent of Q is R, root children 3, leaves 3), scoring
# 10/15/20/25 with the streak bonus; next banks the 70 points and opens the
# harder round 2 (goal 5, shifted rotation), which also plays to a win.
expect {
    started = update(init(1), 1, "{\"kind\":\"Challenge\"}")
    a1 = stdio_update(started, "answer 4")
    a2 = stdio_update(a1, "answer R")
    a3 = stdio_update(a2, "answer 3")
    won = stdio_update(a3, "answer 3")
    next = stdio_update(won, "next")
    b1 = stdio_update(next, "answer R")
    b2 = stdio_update(b1, "answer 3")
    b3 = stdio_update(b2, "answer 3")
    b4 = stdio_update(b3, "answer 1")
    won2 = stdio_update(b4, "answer 0")
    started.challenge_state == "playing"
    and a1.challenge_score == 10 and a1.challenge_streak == 1
    and a2.challenge_score == 25 and a3.challenge_score == 45
    and won.challenge_state == "won" and won.challenge_score == 70
    and won.challenge_streak == 4 and won.challenge_lives == 3
    and Str.contains(stdio_view(won), "WIN")
    and Str.contains(view(won), "Buttons: next | restart | check | quit | help")
    and Str.contains(view(won), "GOAL: 4 correct answers in round 1")
    and Str.contains(view(won), "SCORE: 70")
    and Str.contains(view(won), "Grade: C")
    and Str.contains(view(won), "goal=4")
    and Str.contains(view(won), "score=70")
    and Str.contains(view(won), "lives=3")
    and Str.contains(view(won), "streak=4")
    and Str.contains(view(won), "round=1")
    and next.challenge_state == "playing" and next.challenge_round == 2
    and next.banked_score == 70 and next.challenge_score == 0
    and next.challenge_progress == 0 and next.challenge_lives == 3
    and Str.contains(stdio_view(next), "goal=5")
    and Str.contains(stdio_view(next), "parent id of node U")
    and won2.challenge_state == "won" and won2.challenge_round == 2
    and won2.challenge_score == 250 and won2.challenge_streak == 9
    and Str.contains(stdio_view(won2), "WIN")
}

# Challenge lose to completion: three wrong answers are three strikes.
# Next after a loss retries the same round (no banking, no escalation),
# next mid-round is refused, and the retry plays through to a win.
expect {
    started = stdio_update(init(1), "challenge")
    early_next = next_challenge(started)
    w1 = stdio_update(started, "answer 999")
    w2 = stdio_update(w1, "answer 999")
    lost = stdio_update(w2, "answer 999")
    after = stdio_update(lost, "answer 4")
    next = stdio_update(lost, "next")
    r1 = stdio_update(next, "answer R")
    r2 = stdio_update(r1, "answer 3")
    r3 = stdio_update(r2, "answer 3")
    retry_won = stdio_update(r3, "answer 1")
    early_next.outcome == "refused" and early_next.challenge_state == "playing"
    and w1.challenge_lives == 2 and w1.challenge_streak == 0
    and w2.challenge_lives == 1
    and Str.contains(view(w2), "DANGER: one strike left")
    and lost.challenge_state == "lost" and lost.challenge_lives == 0
    and Str.contains(stdio_view(lost), "LOSE")
    and after.challenge_state == "lost"
    and next.challenge_state == "playing" and next.challenge_round == 1
    and next.challenge_lives == 3 and next.banked_score == 0
    and next.challenge_score == 0 and next.challenge_progress == 0
    and Str.contains(stdio_view(next), "goal=4")
    and Str.contains(stdio_view(next), "retry same round")
    and next.challenge_attempt == 1
    and Str.contains(stdio_view(next), "parent id of node Q")
    and retry_won.challenge_state == "won" and retry_won.challenge_score == 70
}

# Hint costs points even at score 0 (carried as debt against the next
# correct answer), is charged once per question, and gives a real clue
# that does not name the exact answer.
expect {
    started = stdio_update(init(1), "challenge")
    hinted = stdio_update(started, "hint")
    hinted_again = stdio_update(hinted, "hint")
    answered = stdio_update(hinted_again, "answer 4")
    off_hint = update(init(1), 1, "{\"kind\":\"Hint\"}")
    Str.contains(stdio_view(hinted), "HINT cost=5")
    and Str.contains(stdio_view(hinted), "duplicate names are separate nodes")
    and hinted.challenge_score == 0 and hinted.challenge_hint_debt == 5
    and Str.contains(stdio_view(hinted_again), "HINT cost=0")
    and hinted_again.challenge_hint_debt == 5
    and answered.challenge_score == 5 and answered.challenge_hint_debt == 0
    and answered.challenge_streak == 1 and answered.challenge_progress == 1
    and off_hint.outcome == "refused" and off_hint.challenge_state == "off"
}

# Legacy snapshots (no challenge fields) restore with challenge defaults,
# and a mid-challenge snapshot round-trips its score/progress/streak.
expect {
    legacy = restore("{\"root\":\"R\",\"nodes\":[{\"id\":\"Q\",\"name\":\"Projects\",\"parent\":\"R\",\"position\":[0,1]},{\"id\":\"R\",\"name\":\"Root\",\"parent\":null,\"position\":[1,0]},{\"id\":\"U\",\"name\":\"Archive\",\"parent\":\"R\",\"position\":[2,1]},{\"id\":\"V\",\"name\":\"Archive\",\"parent\":\"R\",\"position\":[3,1]}],\"cross_links\":[{\"from\":\"U\",\"to\":\"V\"}],\"outcome\":\"linked\"}")
    played = stdio_update(stdio_update(init(1), "challenge"), "answer 4")
    restored = restore(snapshot(played))
    List.len(legacy.nodes) == 4 and List.len(legacy.links) == 1
    and legacy.challenge_state == "off" and legacy.challenge_round == 1
    and legacy.challenge_lives == 3 and legacy.challenge_score == 0
    and legacy.banked_score == 0 and legacy.challenge_streak == 0
    and Str.contains(snapshot(legacy), "\"score\":0")
    and !Str.contains(snapshot(legacy), "challenge_seed")
    and restored.challenge_state == "playing" and restored.challenge_progress == 1
    and restored.challenge_score == 10 and restored.challenge_streak == 1
    and restored.nodes == played.nodes
    and Str.contains(records(played), "\"score\":10")
}

# Quit mid-round forfeits the unbanked score but keeps banked score, round,
# and hint debt (no quit-and-replay farming); quit after a win banks and
# advances the round; quit outside a challenge keeps the original BYE.
expect {
    started = stdio_update(init(1), "challenge")
    answered = stdio_update(started, "answer 4")
    quit = stdio_update(answered, "quit")
    restarted = stdio_update(quit, "challenge")
    won = stdio_update(stdio_update(stdio_update(stdio_update(init(1), "challenge"), "answer 4"), "answer R"), "answer 3")
    won_done = stdio_update(won, "answer 3")
    quit_won = stdio_update(won_done, "quit")
    round2 = stdio_update(quit_won, "challenge")
    no_game = stdio_update(init(1), "answer 4")
    quit.challenge_state == "off" and quit.banked_score == 0
    and quit.challenge_score == 0 and quit.challenge_round == 1
    and Str.contains(stdio_view(quit), "CHALLENGE quit")
    and stdio_view(stdio_update(quit, "quit")) == "BYE"
    and restarted.challenge_state == "playing" and restarted.banked_score == 0
    and restarted.challenge_progress == 0 and restarted.challenge_score == 0
    and quit_won.challenge_state == "off" and quit_won.banked_score == 70
    and quit_won.challenge_round == 2 and quit_won.challenge_streak == 4
    and round2.challenge_state == "playing" and round2.challenge_round == 2
    and round2.banked_score == 70 and round2.challenge_streak == 4
    and Str.starts_with(stdio_view(no_game), "ERR:")
    and Str.contains(stdio_view(stdio_update(init(1), "help")), "challenge")
    and Str.contains(stdio_view(stdio_update(init(1), "help")), "answer <id-or-number>")
    and Str.contains(stdio_view(stdio_update(init(1), "help")), "restart")
}

# Restart and lose-then-next forfeit unbanked points and keep hint debt:
# a hint bought at score 0 is still paid after a restart, and points
# earned before a loss are never banked by retrying.
expect {
    hinted = stdio_update(stdio_update(init(1), "challenge"), "hint")
    restarted = stdio_update(hinted, "restart")
    answered = stdio_update(restarted, "answer R")
    earned = stdio_update(stdio_update(init(1), "challenge"), "answer 4")
    lost = stdio_update(stdio_update(stdio_update(earned, "answer 999"), "answer 999"), "answer 999")
    retried = stdio_update(lost, "next")
    restarted.challenge_state == "playing" and restarted.challenge_round == 1
    and restarted.challenge_score == 0 and restarted.challenge_hint_debt == 5
    and restarted.challenge_lives == 3 and restarted.challenge_progress == 0
    and Str.contains(stdio_view(restarted), "RESTART")
    and answered.challenge_score == 5 and answered.challenge_hint_debt == 0
    and lost.challenge_state == "lost" and lost.challenge_score == 10
    and retried.challenge_state == "playing" and retried.challenge_round == 1
    and retried.banked_score == 0 and retried.challenge_score == 0
}

# Capitalized commands work, extra words are usage errors with no state
# change, non-numeric answers to numeric questions cost no strike, and
# leading zeros still count as the number.
expect {
    bad_reset = stdio_update(stdio_update(init(1), "add X R Branch"), "reset now")
    started = stdio_update(init(1), "Challenge")
    extra_answer = stdio_update(started, "answer 4 5")
    invalid = stdio_update(started, "answer xyz")
    leading = stdio_update(started, "ANSWER 04")
    extra_hint = stdio_update(leading, "hint please")
    hinted = stdio_update(leading, "HINT")
    locked_reset = stdio_update(hinted, "reset")
    extra_quit = stdio_update(hinted, "quit now")
    json_caps = update(init(1), 1, "{\"kind\":\"CHALLENGE\"}")
    json_number = update(json_caps, 1, "{\"kind\":\"Answer\",\"answer\":4}")
    List.len(bad_reset.nodes) == 5
    and Str.starts_with(stdio_view(bad_reset), "ERR:")
    and started.challenge_state == "playing"
    and Str.starts_with(stdio_view(extra_answer), "ERR:")
    and extra_answer.challenge_progress == 0 and extra_answer.challenge_lives == 3
    and Str.starts_with(stdio_view(invalid), "ERR:")
    and invalid.challenge_lives == 3 and invalid.challenge_progress == 0
    and leading.challenge_progress == 1 and leading.challenge_score == 10
    and Str.starts_with(stdio_view(extra_hint), "ERR:")
    and extra_hint.challenge_score == 10 and extra_hint.challenge_hint_debt == 0
    and hinted.challenge_score == 5
    and Str.starts_with(stdio_view(locked_reset), "ERR:")
    and locked_reset.challenge_state == "playing" and locked_reset.challenge_score == 5
    and Str.starts_with(stdio_view(extra_quit), "ERR:")
    and extra_quit.challenge_state == "playing"
    and json_caps.challenge_state == "playing"
    and json_number.challenge_progress == 1 and json_number.challenge_score == 10
}

# Mid-round the map tools are not an oracle: outline is refused, edits are
# locked, and the semantic view hides the tree, links, and exact counts.
expect {
    started = stdio_update(init(1), "challenge")
    outlined = stdio_update(started, "outline")
    renamed = stdio_update(started, "rename Q Hacked")
    added = stdio_update(started, "add X R Branch")
    linked = stdio_update(started, "link Q U")
    reparented = update(started, 1, "{\"kind\":\"Reparent\",\"id\":\"U\",\"new_parent\":\"Q\"}")
    Str.starts_with(stdio_view(outlined), "ERR:")
    and renamed.outcome == "refused" and added.outcome == "refused"
    and linked.outcome == "refused" and reparented.outcome == "refused"
    and List.len(added.nodes) == 4 and List.len(linked.links) == 0
    and Str.contains(view(started), "Buttons: hint | restart | check | quit | help")
    and Str.contains(view(started), "GOAL:")
    and Str.contains(view(started), "DANGER:")
    and Str.contains(view(started), "SCORE: 0")
    and Str.contains(view(started), "Grade:")
    and !Str.contains(view(started), "Q:Projects")
    and !Str.contains(view(started), "nodes=4")
    and Str.contains(view(started), "nodes=?")
}

# Forged snapshots are recomputed and clamped: the stored score total is
# ignored, impossible progress/lives resolve to won/lost, streak/score/
# banked/debt are capped at earnable values, bogus links are dropped and
# deduplicated, and an unknown outcome is normalized.
expect {
    forged = {
        ..initial,
        links: [{ from: "Q", to: "Q" }, { from: "Q", to: "U" }, { from: "Q", to: "U" }, { from: "Q", to: "missing" }],
        outcome: "hacked",
        challenge_state: "playing",
        challenge_round: 1,
        challenge_score: 999999,
        banked_score: 999999,
        challenge_lives: 0,
        challenge_streak: 999,
        challenge_progress: 999,
        challenge_hint_debt: 999999,
    }
    restored = restore(snapshot(forged))
    dead = restore(snapshot({ ..initial, challenge_state: "playing", challenge_progress: 1, challenge_lives: 0, challenge_streak: 5, challenge_score: 999, challenge_hint_debt: 999 }))
    score_only = restore("{\"root\":\"R\",\"nodes\":[{\"id\":\"R\",\"name\":\"Root\",\"parent\":null,\"position\":[1,0]}],\"score\":999999,\"challenge_state\":\"playing\",\"challenge_score\":0,\"banked_score\":0}")
    restored.challenge_state == "won" and restored.challenge_progress == 4
    and restored.challenge_lives == 1 and restored.challenge_streak == 4
    and restored.challenge_score == 70 and restored.banked_score == 0
    and restored.challenge_hint_debt == 5 and restored.outcome == "init"
    and List.len(restored.links) == 1
    and dead.challenge_state == "lost" and dead.challenge_lives == 0
    and dead.challenge_streak == 0 and dead.challenge_score == 10
    and dead.challenge_hint_debt == 5
    and total_score(score_only) == 0 and score_only.challenge_state == "playing"
}

# The seed rotates the question sequence and survives snapshot/restore,
# while seeds 0/1 keep the legacy opening question and snapshot format.
expect {
    legacy_open = stdio_update(init(1), "challenge")
    seeded_open = stdio_update(init(2), "challenge")
    seeded_restored = restore(snapshot(seeded_open))
    checked = stdio_update(seeded_restored, "check")
    Str.contains(stdio_view(legacy_open), "how many nodes")
    and Str.contains(stdio_view(seeded_open), "how many children does root R have")
    and seeded_restored.challenge_seed == 2
    and Str.contains(snapshot(seeded_open), "\"challenge_seed\":2")
    and Str.contains(stdio_view(checked), "how many children does root R have")
    and !Str.contains(snapshot(init(1)), "challenge_seed")
}

expect restore(snapshot(init(1766560007919))).challenge_seed == 1766560007919

# Buttons are verbatim and state-aware (no dead or capitalised entries),
# junk is a loud ERR with zero game-state change, and the deck kinds
# outline/help/reset work through JSON exactly as in the terminal.
expect {
    off = init(1)
    playing = stdio_update(off, "challenge")
    won = stdio_update(stdio_update(stdio_update(stdio_update(off, "challenge"), "answer 4"), "answer R"), "answer 3")
    won_done = stdio_update(won, "answer 3")
    lost = stdio_update(stdio_update(stdio_update(playing, "answer 999"), "answer 999"), "answer 999")
    junk = stdio_update(playing, "frobnicate")
    json_junk = update(playing, 1, "{\"kind\":\"Frobnicate\"}")
    json_outline_off = update(off, 1, "{\"kind\":\"Outline\"}")
    json_outline_live = update(playing, 1, "{\"kind\":\"Outline\"}")
    json_help = update(playing, 1, "{\"kind\":\"Help\"}")
    grown = update(off, 1, "{\"kind\":\"AddNode\",\"id\":\"X\",\"name\":\"Branch\",\"parent\":\"R\",\"x\":4,\"y\":2}")
    json_reset = update(grown, 1, "{\"kind\":\"Reset\"}")
    Str.contains(view(off), "Buttons: challenge | outline | check | reset | help | quit")
    and Str.contains(view(playing), "Buttons: hint | restart | check | quit | help")
    and Str.contains(view(won_done), "Buttons: next | restart | check | quit | help")
    and Str.contains(view(lost), "Buttons: next | restart | check | quit | help")
    and Str.starts_with(stdio_view(junk), "ERR:")
    and junk.challenge_state == "playing" and junk.challenge_score == 0
    and junk.challenge_progress == 0 and junk.challenge_lives == 3
    and List.len(junk.nodes) == 4
    and json_junk.outcome == "refused" and json_junk.challenge_state == "playing"
    and json_outline_off.outcome == "outline" and json_outline_live.outcome == "refused"
    and json_help.outcome == "help" and json_help.challenge_state == "playing"
    and List.len(grown.nodes) == 5 and List.len(json_reset.nodes) == 4
}

# Won/lost states are not an oracle either: the outline and exact counts
# stay hidden until quit/next/restart, so a retry cannot be pre-read.
expect {
    won = stdio_update(stdio_update(stdio_update(stdio_update(init(1), "challenge"), "answer 4"), "answer R"), "answer 3")
    won_done = stdio_update(won, "answer 3")
    lost = stdio_update(stdio_update(stdio_update(stdio_update(init(1), "challenge"), "answer 999"), "answer 999"), "answer 999")
    Str.starts_with(stdio_view(stdio_update(won_done, "outline")), "ERR:")
    and Str.starts_with(stdio_view(stdio_update(lost, "outline")), "ERR:")
    and !Str.contains(view(won_done), "Q:Projects")
    and !Str.contains(view(lost), "Q:Projects")
    and !Str.contains(view(won_done), "nodes=4")
    and Str.contains(view(lost), "nodes=?")
    and update(won_done, 1, "{\"kind\":\"Outline\"}").outcome == "refused"
}

# Quit-then-reset cannot wipe hint debt or banked progression: reset
# restores the map only, and the rotated retry still pays the debt.
expect {
    hinted = stdio_update(stdio_update(init(1), "challenge"), "hint")
    quit = stdio_update(hinted, "quit")
    reset = stdio_update(quit, "reset")
    replay = stdio_update(reset, "challenge")
    answered = stdio_update(replay, "answer R")
    won = stdio_update(stdio_update(stdio_update(stdio_update(init(1), "challenge"), "answer 4"), "answer R"), "answer 3")
    banked = stdio_update(stdio_update(won, "answer 3"), "quit")
    reset_banked = stdio_update(banked, "reset")
    round2 = stdio_update(reset_banked, "challenge")
    round2_answered = stdio_update(round2, "answer R")
    reset.challenge_state == "off" and List.len(reset.nodes) == 4
    and reset.challenge_hint_debt == 5 and reset.challenge_attempt == 1
    and reset.challenge_round == 1 and reset.banked_score == 0
    and Str.contains(stdio_view(replay), "parent id of node Q")
    and answered.challenge_score == 5 and answered.challenge_hint_debt == 0
    and reset_banked.banked_score == 70 and reset_banked.challenge_round == 2
    and reset_banked.challenge_streak == 4
    and round2.challenge_round == 2 and round2_answered.challenge_score == 40
}

# Winning round 1000 finishes the challenge for good: next/quit bank it,
# challenge/reset/snapshot-restore cannot resurrect the richest round,
# and a forged finished flag below round 1000 is normalized away.
expect {
    champion = { ..initial, challenge_state: "won", challenge_round: 1000, challenge_progress: 1003, challenge_score: 12345, banked_score: 999, challenge_streak: 50 }
    finished = next_challenge(champion)
    quit_finished = quit_challenge(champion)
    refused = stdio_update(finished, "challenge")
    reset = stdio_update(finished, "reset")
    restored = restore(snapshot(finished))
    forged = restore(snapshot({ ..initial, challenge_finished: Bool.True }))
    finished.challenge_state == "off" and finished.challenge_finished
    and finished.banked_score == 13344 and finished.challenge_score == 0
    and quit_finished.challenge_finished and quit_finished.banked_score == 13344
    and Str.starts_with(stdio_view(refused), "ERR:")
    and refused.challenge_state == "off"
    and Str.contains(view(finished), "Buttons: outline | check | reset | help | quit")
    and reset.challenge_finished and reset.banked_score == 13344
    and reset.challenge_round == 1000
    and Str.contains(snapshot(finished), "challenge_finished")
    and restored.challenge_finished and restored.banked_score == 13344
    and !forged.challenge_finished
}

# Every grade S-F is reachable, and S is earned in real play: round 1's
# 70 is banked by `next` into round 2, round 2 adds 250 unbanked (so
# banked is still 70 at the win), and `next` banks it for 320; then
# round 3 (goal 6, entering streak 9) scores
# 75+80+85+90+95+100 = 525 for a total of 845.
expect {
    r1 = stdio_update(stdio_update(stdio_update(stdio_update(stdio_update(init(1), "challenge"), "answer 4"), "answer R"), "answer 3"), "answer 3")
    r2_start = stdio_update(r1, "next")
    r2 = stdio_update(stdio_update(stdio_update(stdio_update(stdio_update(r2_start, "answer R"), "answer 3"), "answer 3"), "answer 1"), "answer 0")
    r3_start = stdio_update(r2, "next")
    r3 = stdio_update(stdio_update(stdio_update(stdio_update(stdio_update(stdio_update(r3_start, "answer 3"), "answer 3"), "answer 1"), "answer 0"), "answer 4"), "answer R")
    grade_for_score(0) == "F" and grade_for_score(1) == "D"
    and grade_for_score(70) == "C" and grade_for_score(150) == "B"
    and grade_for_score(300) == "A" and grade_for_score(500) == "S"
    and r2.banked_score == 70 and r2.challenge_score == 250
    and r3_start.banked_score == 320 and r3_start.challenge_round == 3
    and r3.challenge_state == "won" and r3.challenge_score == 525
    and total_score(r3) == 845 and grade_for_score(total_score(r3)) == "S"
    and Str.contains(view(r3), "SCORE: 845")
}

# The attempt rotation persists additively in snapshots (legacy/idle
# snapshots stay byte-identical) and a forged attempt is clamped.
expect {
    quit = stdio_update(stdio_update(stdio_update(init(1), "challenge"), "hint"), "quit")
    restored = restore(snapshot(quit))
    forged = restore(snapshot({ ..initial, challenge_attempt: 999999999 }))
    Str.contains(snapshot(quit), "\"challenge_attempt\":1")
    and !Str.contains(snapshot(init(1)), "challenge_attempt")
    and !Str.contains(snapshot(init(1)), "challenge_finished")
    and restored.challenge_attempt == 1 and restored.challenge_hint_debt == 5
    and restored.challenge_state == "off" and restored.banked_score == 0
    and forged.challenge_attempt == 1000000
}

# --- Shared Primitives & Transclude integration -----------------------------

canonical_item_uri : Str -> Str
canonical_item_uri = |id| Primitives.canonical_uri("mind-map", "node", id)

expect {
    u = canonical_item_uri("root")
    u == "id.mind-map/v1:node:root"
        and Primitives.extract_refs("See [[note:index]]") == ["note:index"]
        and (match Transclude.parse_directives("@ref(target=\"${u}\")") { Ok(d) => List.len(d) == 1, Err(_) => Bool.False })
}

mind_map_transclude_refs : Model -> List(Str)
mind_map_transclude_refs = |model|
    List.fold(model.nodes, [], |acc, n| {
        match Transclude.parse_directives(n.name) {
            Ok(dirs) => List.concat(acc, List.map(dirs, |d| d.target))
            Err(_) => acc
        }
    })

expect Str.contains(records(init(0)), "\"root\":")
