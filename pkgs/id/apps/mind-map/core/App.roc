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
## - Optional deterministic challenge rounds (`challenge`/`answer`/`hint`/`next`)
##   asking node-count, parent, children, leaf, depth, and cross-link questions
##   about the current map; ordinary editing behaviour is unchanged.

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

init : U64 -> Model
init = |_seed| initial

stdio_init : U64 -> Model
stdio_init = |_seed| initial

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
    kind = RocJson.get_string_or(doc, "kind", "")
    if kind == "AddCrossLink" {
        add_link(model, RocJson.get_string_or(doc, "source", ""), RocJson.get_string_or(doc, "target", ""))
    } else if kind == "Reparent" {
        reparent(model, RocJson.get_string_or(doc, "id", ""), RocJson.get_string_or(doc, "new_parent", ""))
    } else if kind == "Rename" {
        rename_node(model, RocJson.get_string_or(doc, "id", ""), RocJson.get_string_or(doc, "name", ""))
    } else if kind == "AddNode" {
        add_node(model, RocJson.get_string_or(doc, "id", ""), RocJson.get_string_or(doc, "name", ""), RocJson.get_string_or(doc, "parent", ""), u64_field(doc, "x"), u64_field(doc, "y"))
    } else if kind == "Challenge" or kind == "challenge" {
        start_challenge(model)
    } else if kind == "Answer" or kind == "answer" {
        given = RocJson.get_string_or(doc, "answer", "")
        answer_challenge(model, if given == "" { RocJson.get_string_or(doc, "value", "") } else { given })
    } else if kind == "Hint" or kind == "hint" {
        hint_challenge(model)
    } else if kind == "Next" or kind == "next" {
        next_challenge(model)
    } else if kind == "Check" or kind == "check" {
        if model.challenge_state == "playing" { { ..model, outcome: "challenge" } } else { { ..model, outcome: "refused" } }
    } else if kind == "QuitChallenge" or kind == "quit_challenge" {
        quit_challenge(model)
    } else {
        { ..model, outcome: "refused" }
    }
}

add_link : Model, Str, Str -> Model
add_link = |model, source, target|
    if source != target and has_node(model.nodes, source) and has_node(model.nodes, target) and !has_link(model.links, source, target) {
        { ..model, links: List.append(model.links, { from: source, to: target }), outcome: "linked" }
    } else {
        { ..model, outcome: "refused" }
    }

reparent : Model, Str, Str -> Model
reparent = |model, id, new_parent|
    if id == model.root or !has_node(model.nodes, id) or !has_node(model.nodes, new_parent) {
        { ..model, outcome: "refused" }
    } else if reaches(model.nodes, new_parent, id, List.len(model.nodes) + 1) {
        { ..model, outcome: "refused-cycle" }
    } else {
        next_nodes = List.map(model.nodes, |n| if n.id == id { { ..n, parent: new_parent } } else { n })
        { ..model, nodes: next_nodes, outcome: "moved" }
    }

rename_node : Model, Str, Str -> Model
rename_node = |model, id, name|
    if has_node(model.nodes, id) and name != "" {
        next_nodes = List.map(model.nodes, |n| if n.id == id { { ..n, name: name } } else { n })
        { ..model, nodes: next_nodes, outcome: "renamed" }
    } else {
        { ..model, outcome: "refused" }
    }

add_node : Model, Str, Str, Str, U64, U64 -> Model
add_node = |model, id, name, parent, x, y|
    if id == "" or has_node(model.nodes, id) or !has_node(model.nodes, parent) {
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
# round). Questions rotate by round + progress through: node count, parent
# of a picked node, root children, leaves, depth of a picked node, and
# cross-link count, so later rounds ask a shifted, longer sequence for more
# points. A hint costs 5*N points, charged against the round score first
# and any remainder carried as hint debt against future correct answers, so
# a hint is never free even at score 0. `next` (only after a win or loss)
# banks the round score and starts the harder next round; `quit` during a
# challenge banks and returns to ordinary editing.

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

challenge_summary : Model -> Str
challenge_summary = |model| "challenge state=${model.challenge_state} round=${U64.to_str(model.challenge_round)} goal=${U64.to_str(goal_for_round(model.challenge_round))} progress=${U64.to_str(model.challenge_progress)}/${U64.to_str(goal_for_round(model.challenge_round))} score=${U64.to_str(total_score(model))} banked=${U64.to_str(model.banked_score)} lives=${U64.to_str(model.challenge_lives)} streak=${U64.to_str(model.challenge_streak)}"

challenge_prompt : Model -> Str
challenge_prompt = |model|
    if model.challenge_state == "playing" {
        "question: ${challenge_question(model)}"
    } else if model.challenge_state == "won" {
        "round won; use next for a harder round or quit to go back"
    } else if model.challenge_state == "lost" {
        "round lost; use next for a harder round or quit to go back"
    } else {
        "use challenge to start a round"
    }

question_kind : Model -> U64
question_kind = |model| {
    offset = if model.challenge_round > 0 { model.challenge_round - 1 } else { 0 }
    (model.challenge_progress + offset) % 6
}

picked_node : Model -> Node
picked_node = |model| {
    non_root = List.keep_if(model.nodes, |n| n.parent != "")
    pool = if List.is_empty(non_root) { model.nodes } else { non_root }
    if List.is_empty(pool) {
        { id: model.root, name: model.root, parent: "", x: 0, y: 0 }
    } else {
        idx = (model.challenge_round * 2 + model.challenge_progress) % List.len(pool)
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
        "use outline: every node appears exactly once, starting with root ${model.root}; count its lines"
    } else if kind == 1 {
        if picked.parent == "" {
            "the root is the one node with no parent; its id is the root= value in the status line"
        } else {
            "node ${picked.id} is at depth ${U64.to_str(depth_of(model, picked.id))}; its parent sits one indent level above it in outline"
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
            "root depth is 0 and node ${picked.id}'s parent is ${picked.parent}; count the steps from ${picked.id} up to the root"
        }
    } else {
        "count only directed cross-links from the Cross-Links list, not parent tree edges"
    }
}

start_challenge : Model -> Model
start_challenge = |model|
    if model.challenge_state == "off" {
        {
            ..model,
            challenge_state: "playing",
            challenge_round: 1,
            challenge_score: 0,
            challenge_lives: 3,
            challenge_streak: 0,
            challenge_progress: 0,
            challenge_hint_used: Bool.False,
            outcome: "challenge",
        }
    } else if model.challenge_state == "playing" {
        { ..model, outcome: "challenge" }
    } else {
        { ..model, outcome: "refused" }
    }

answer_challenge : Model, Str -> Model
answer_challenge = |model, given|
    if model.challenge_state != "playing" or given == "" {
        { ..model, outcome: "refused" }
    } else if given == challenge_answer(model) {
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

next_challenge : Model -> Model
next_challenge = |model|
    if model.challenge_state == "won" or model.challenge_state == "lost" {
        {
            ..model,
            challenge_state: "playing",
            challenge_round: if model.challenge_round < 1000 { model.challenge_round + 1 } else { model.challenge_round },
            challenge_score: 0,
            banked_score: model.banked_score + model.challenge_score,
            challenge_lives: 3,
            challenge_streak: if model.challenge_state == "won" { model.challenge_streak } else { 0 },
            challenge_progress: 0,
            challenge_hint_used: Bool.False,
            outcome: "challenge-next",
        }
    } else {
        { ..model, outcome: "refused" }
    }

quit_challenge : Model -> Model
quit_challenge = |model|
    if model.challenge_state == "off" {
        { ..model, outcome: "refused" }
    } else {
        {
            ..model,
            challenge_state: "off",
            challenge_round: 1,
            challenge_score: 0,
            banked_score: model.banked_score + model.challenge_score,
            challenge_lives: 3,
            challenge_streak: 0,
            challenge_progress: 0,
            challenge_hint_used: Bool.False,
            outcome: "challenge-quit",
        }
    }

# --- Stdio update / view ---------------------------------------------------

stdio_update : Model, Str -> Model
stdio_update = |model, raw_line| {
    cmd = Line.parse_line(raw_line)
    match cmd.command {
        "" => model
        "quit" =>
            if model.challenge_state == "off" {
                { ..model, stdio_reply: "BYE" }
            } else {
                m1 = quit_challenge(model)
                { ..m1, stdio_reply: "CHALLENGE quit ${challenge_summary(m1)} back to mind map" }
            }
        "challenge" => {
            m1 = start_challenge(model)
            { ..m1, stdio_reply: "CHALLENGE ${challenge_summary(m1)} ${challenge_prompt(m1)}" }
        }
        "answer" => {
            given = Line.arg(cmd, 0) ?? ""
            if model.challenge_state != "playing" {
                { ..model, stdio_reply: "ERR: no_challenge (use challenge to start)" }
            } else if given == "" {
                { ..model, stdio_reply: "ERR: usage answer <id-or-number>" }
            } else {
                correct = given == challenge_answer(model)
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
            if model.challenge_state != "playing" {
                { ..model, stdio_reply: "ERR: no_challenge (use challenge to start)" }
            } else {
                cost = if model.challenge_hint_used { 0 } else { hint_cost(model) }
                clue = challenge_hint(model)
                m1 = hint_challenge(model)
                { ..m1, stdio_reply: "HINT cost=${U64.to_str(cost)} clue: ${clue} ${challenge_summary(m1)} ${challenge_prompt(m1)}" }
            }
        "next" =>
            if model.challenge_state == "won" or model.challenge_state == "lost" {
                m1 = next_challenge(model)
                { ..m1, stdio_reply: "NEXT ${challenge_summary(m1)} ${challenge_prompt(m1)}" }
            } else {
                { ..model, stdio_reply: "ERR: next only after win or lose" }
            }
        "check" => { ..model, stdio_reply: "CHECK ${challenge_summary(model)} ${challenge_prompt(model)}" }
        "rename" => {
            rest = tail_after_first_space(cmd.raw)
            sp = RocText.split_first_word(rest)
            m1 = rename_node(model, sp.first, sp.rest)
            { ..m1, stdio_reply: "RENAME ${sp.first} outcome=${m1.outcome}" }
        }
        "reparent" => {
            id = Line.arg(cmd, 0) ?? ""
            np = Line.arg(cmd, 1) ?? ""
            m1 = reparent(model, id, np)
            { ..m1, stdio_reply: "REPARENT ${id} -> ${np} outcome=${m1.outcome}" }
        }
        "link" => {
            src = Line.arg(cmd, 0) ?? ""
            dst = Line.arg(cmd, 1) ?? ""
            m1 = add_link(model, src, dst)
            { ..m1, stdio_reply: "LINK ${src}->${dst} outcome=${m1.outcome}" }
        }
        "add" => {
            rest = tail_after_first_space(cmd.raw)
            sp1 = RocText.split_first_word(rest)
            sp2 = RocText.split_first_word(sp1.rest)
            m1 = add_node(model, sp1.first, sp2.rest, sp2.first, List.len(model.nodes), 2)
            { ..m1, stdio_reply: "ADD ${sp1.first} outcome=${m1.outcome}" }
        }
        "outline" => {
            lines = outline_lines(model.nodes, model.root, 0, 8)
            { ..model, stdio_reply: "OUTLINE ${Str.join_with(lines, " ; ")}" }
        }
        "reset" => initial
        "clear" => initial
        "help" => { ..model, stdio_reply: help_text }
        "usage" => { ..model, stdio_reply: help_text }
        _ => { ..model, stdio_reply: "ERR: unknown_command" }
    }
}

help_text : Str
help_text = "COMMANDS: rename <id> <name> | reparent <id> <parent> | link <src> <dst> | add <id> <parent> <name> | outline | challenge | answer <id-or-number> | hint | next | check | reset | clear | help | usage | quit"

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

view : Model -> Str
view = |model| {
    tree_items = List.map(outline_lines(model.nodes, model.root, 0, 12), Ui.item_text)
    link_items = if List.is_empty(model.links) {
        [Ui.item_text("(no cross-links)")]
    } else {
        List.map(model.links, |l| Ui.item_text("${l.from} -> ${l.to}"))
    }
    doc = Ui.doc(
        "Mind Map",
        Ui.document([
            Ui.page("Mind Map", [
                Ui.section("Outline", [Ui.list("unordered", tree_items)]),
                Ui.section("Cross-Links", [Ui.list("unordered", link_items)]),
                Ui.section("Challenge", [
                    Ui.list("unordered", [
                        Ui.item_text("[Challenge] [Hint] [Next]"),
                        Ui.item_text(challenge_summary(model)),
                        Ui.item_text(challenge_prompt(model)),
                    ]),
                ]),
                Ui.status_bar_text(
                    "mind-map",
                    "root=${model.root} nodes=${U64.to_str(List.len(model.nodes))} links=${U64.to_str(List.len(model.links))} outcome=${model.outcome} ${challenge_summary(model)}",
                ),
            ]),
        ]),
        [
            Ui.action("add", "add_node", "Add Node"),
            Ui.action("link", "add_link", "Cross-Link"),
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
wants = |_model| "{}"

records : Model -> Str
records = |model| encode_doc(model)

snapshot : Model -> Str
snapshot = |model| encode_doc(model)

encode_doc : Model -> Str
encode_doc = |model| {
    nodes_j = Str.join_with(List.map(model.nodes, encode_node), ",")
    links_j = Str.join_with(List.map(model.links, encode_link), ",")
    hint_used_j = if model.challenge_hint_used { "true" } else { "false" }
    "{\"root\":${Line.json_quote(model.root)},\"nodes\":[${nodes_j}],\"cross_links\":[${links_j}],\"outcome\":${Line.json_quote(model.outcome)},\"challenge_state\":${Line.json_quote(model.challenge_state)},\"challenge_round\":${U64.to_str(model.challenge_round)},\"score\":${U64.to_str(total_score(model))},\"challenge_score\":${U64.to_str(model.challenge_score)},\"banked_score\":${U64.to_str(model.banked_score)},\"lives\":${U64.to_str(model.challenge_lives)},\"streak\":${U64.to_str(model.challenge_streak)},\"challenge_progress\":${U64.to_str(model.challenge_progress)},\"challenge_hint_used\":${hint_used_j},\"challenge_hint_debt\":${U64.to_str(model.challenge_hint_debt)}}"
}

encode_node : Node -> Str
encode_node = |n| {
    parent_j = if n.parent == "" { "null" } else { Line.json_quote(n.parent) }
    "{\"id\":${Line.json_quote(n.id)},\"name\":${Line.json_quote(n.name)},\"parent\":${parent_j},\"position\":[${U64.to_str(n.x)},${U64.to_str(n.y)}]}"
}

encode_link : CrossLink -> Str
encode_link = |l| "{\"from\":${Line.json_quote(l.from)},\"to\":${Line.json_quote(l.to)}}"

restore : Str -> Model
restore = |text| match RocJson.decode(text) {
    Err(_) => initial
    Ok(doc) => {
        root_id = RocJson.get_string_or(doc, "root", "")
        nodes = List.map(RocJson.get_array_or(doc, "nodes", []), decode_node)
        if !valid_parent_tree(root_id, nodes) {
            initial
        } else {
            {
                root: root_id,
                nodes: nodes,
                links: List.map(RocJson.get_array_or(doc, "cross_links", []), decode_link),
                outcome: RocJson.get_string_or(doc, "outcome", ""),
                stdio_reply: "READY mind-map",
                challenge_state: decode_challenge_state(RocJson.get_string_or(doc, "challenge_state", "")),
                challenge_round: clamp_u64(u64_field_or(doc, "challenge_round", 1), 1, 1000),
                challenge_score: clamp_u64(u64_field_or(doc, "challenge_score", 0), 0, 1000000),
                banked_score: clamp_u64(u64_field_or(doc, "banked_score", 0), 0, 1000000),
                challenge_lives: clamp_u64(u64_field_or(doc, "lives", 3), 0, 3),
                challenge_streak: clamp_u64(u64_field_or(doc, "streak", 0), 0, 1000),
                challenge_progress: clamp_u64(u64_field_or(doc, "challenge_progress", 0), 0, 1000),
                challenge_hint_used: RocJson.get_bool_or(doc, "challenge_hint_used", Bool.False),
                challenge_hint_debt: clamp_u64(u64_field_or(doc, "challenge_hint_debt", 0), 0, 1000000),
            }
        }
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
    {
        id: node_text(id),
        name: node_text(name),
        parent: node_text(parent),
        x: as_u64(List.get(pos, 0) ?? RocJson.Null),
        y: as_u64(List.get(pos, 1) ?? RocJson.Null),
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

# Challenge win: round 1 goal is 4 correct answers (node count 4, parent of
# Q is R, root children 3, leaves 3), scoring 10/15/20/25 with the streak
# bonus; next banks the 70 points and opens the harder round 2 (goal 5).
expect {
    started = update(init(1), 1, "{\"kind\":\"Challenge\"}")
    a1 = stdio_update(started, "answer 4")
    a2 = stdio_update(a1, "answer R")
    a3 = stdio_update(a2, "answer 3")
    won = stdio_update(a3, "answer 3")
    next = stdio_update(won, "next")
    started.challenge_state == "playing"
    and a1.challenge_score == 10 and a1.challenge_streak == 1
    and a2.challenge_score == 25 and a3.challenge_score == 45
    and won.challenge_state == "won" and won.challenge_score == 70
    and won.challenge_streak == 4 and won.challenge_lives == 3
    and Str.contains(stdio_view(won), "WIN")
    and Str.contains(view(won), "[Challenge] [Hint] [Next]")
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
}

# Challenge lose: three wrong answers are three strikes; next after a loss
# still banks (here 0) and starts round 2, while next mid-round is refused.
expect {
    started = stdio_update(init(1), "challenge")
    early_next = next_challenge(started)
    w1 = stdio_update(started, "answer 999")
    w2 = stdio_update(w1, "answer 999")
    lost = stdio_update(w2, "answer 999")
    after = stdio_update(lost, "answer 4")
    next = stdio_update(lost, "next")
    early_next.outcome == "refused" and early_next.challenge_state == "playing"
    and w1.challenge_lives == 2 and w1.challenge_streak == 0
    and w2.challenge_lives == 1
    and lost.challenge_state == "lost" and lost.challenge_lives == 0
    and Str.contains(stdio_view(lost), "LOSE")
    and after.challenge_state == "lost"
    and next.challenge_state == "playing" and next.challenge_round == 2
    and next.challenge_lives == 3 and next.banked_score == 0
    and Str.contains(stdio_view(next), "goal=5")
}

# Hint costs points even at score 0 (carried as debt against the next
# correct answer), is charged once per question, and gives a real clue.
expect {
    started = stdio_update(init(1), "challenge")
    hinted = stdio_update(started, "hint")
    hinted_again = stdio_update(hinted, "hint")
    answered = stdio_update(hinted_again, "answer 4")
    off_hint = update(init(1), 1, "{\"kind\":\"Hint\"}")
    Str.contains(stdio_view(hinted), "HINT cost=5")
    and Str.contains(stdio_view(hinted), "outline")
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
    and restored.challenge_state == "playing" and restored.challenge_progress == 1
    and restored.challenge_score == 10 and restored.challenge_streak == 1
    and restored.nodes == played.nodes
    and Str.contains(records(played), "\"score\":10")
}

# Quit during a challenge banks and goes back to the map; quit outside a
# challenge keeps the original BYE, and answers need a running challenge.
expect {
    started = stdio_update(init(1), "challenge")
    answered = stdio_update(started, "answer 4")
    quit = stdio_update(answered, "quit")
    restarted = stdio_update(quit, "challenge")
    no_game = stdio_update(init(1), "answer 4")
    quit.challenge_state == "off" and quit.banked_score == 10
    and quit.challenge_score == 0 and quit.challenge_round == 1
    and Str.contains(stdio_view(quit), "CHALLENGE quit")
    and stdio_view(stdio_update(quit, "quit")) == "BYE"
    and restarted.challenge_state == "playing" and restarted.banked_score == 10
    and Str.starts_with(stdio_view(no_game), "ERR:")
    and Str.contains(stdio_view(stdio_update(init(1), "help")), "challenge")
    and Str.contains(stdio_view(stdio_update(init(1), "help")), "answer <id-or-number>")
}
