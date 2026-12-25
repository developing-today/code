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
    kind = str_field(doc, "kind")
    if kind == "AddCrossLink" {
        add_link(model, str_field(doc, "source"), str_field(doc, "target"))
    } else if kind == "Reparent" {
        reparent(model, str_field(doc, "id"), str_field(doc, "new_parent"))
    } else if kind == "Rename" {
        rename_node(model, str_field(doc, "id"), str_field(doc, "name"))
    } else if kind == "AddNode" {
        add_node(model, str_field(doc, "id"), str_field(doc, "name"), str_field(doc, "parent"), u64_field(doc, "x"), u64_field(doc, "y"))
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

# --- Stdio update / view ---------------------------------------------------

stdio_update : Model, Str -> Model
stdio_update = |model, raw_line| {
    cmd = Line.parse_line(raw_line)
    match cmd.command {
        "" => model
        "quit" => { ..model, stdio_reply: "BYE" }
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
help_text = "COMMANDS: rename <id> <name> | reparent <id> <parent> | link <src> <dst> | add <id> <parent> <name> | outline | reset | clear | help | usage | quit"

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
                Ui.status_bar_text(
                    "mind-map",
                    "root=${model.root} nodes=${U64.to_str(List.len(model.nodes))} links=${U64.to_str(List.len(model.links))} outcome=${model.outcome}",
                ),
            ]),
        ]),
        [Ui.action("add", "add_node", "Add Node"), Ui.action("link", "add_link", "Cross-Link")],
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
    "{\"root\":${Line.json_quote(model.root)},\"nodes\":[${nodes_j}],\"cross_links\":[${links_j}],\"outcome\":${Line.json_quote(model.outcome)}}"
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
        root_id = str_field(doc, "root")
        nodes = List.map(RocJson.get_array_or(doc, "nodes", []), decode_node)
        if !valid_parent_tree(root_id, nodes) {
            initial
        } else {
            {
                root: root_id,
                nodes: nodes,
                links: List.map(RocJson.get_array_or(doc, "cross_links", []), decode_link),
                outcome: str_field(doc, "outcome"),
                stdio_reply: "READY mind-map",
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
decode_link = |item| { from: str_field(item, "from"), to: str_field(item, "to") }

# --- Shared helpers --------------------------------------------------------

str_field : RocJson, Str -> Str
str_field = |val, key| RocJson.get_string_or(val, key, "")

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
