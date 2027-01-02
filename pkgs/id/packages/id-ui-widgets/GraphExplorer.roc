## Zero-dependency Graph Explorer widget for browsing nodes, typed edges,
## backlinks, and quick-jump targets across boards, pages, keys, and notes.
GraphExplorer := {}.{
    Node := { id : Str, kind : Str, label : Str, source_app : Str }.{}
    Edge := { from : Str, to : Str, relation : Str }.{}
    View := {
        focus : Str,
        nodes : List(Node),
        edges : List(Edge),
        outgoing : List(Edge),
        backlinks : List(Edge),
    }.{}

    ## Compute outgoing edges and backlinks for `focus`.
    explore : List(Node), List(Edge), Str -> View
    explore = |nodes, edges, focus| {
        outgoing = List.keep_if(edges, |e| e.from == focus)
        backlinks = List.keep_if(edges, |e| e.to == focus)
        { focus, nodes, edges, outgoing, backlinks }
    }

    ## Deduplicated list of quick-jump target IDs reachable from the focus node.
    jump_targets : View -> List(Str)
    jump_targets = |view| {
        raw = List.concat(
            List.map(view.outgoing, |e| e.to),
            List.map(view.backlinks, |e| e.from),
        )
        List.fold(raw, [], |acc, id| {
            if id == "" or id == view.focus or List.any(acc, |x| x == id) {
                acc
            } else {
                List.append(acc, id)
            }
        })
    }

    ## Render a plain-text explorer view with focus node, outgoing edges,
    ## backlinks, and quick-jump references (`[[id]]`).
    render : View -> Str
    render = |view| {
        focus_label = match List.find_first(view.nodes, |n| n.id == view.focus) {
            Ok(n) => "${n.id} (${n.kind}, ${n.source_app}): ${n.label}"
            Err(_) => if view.focus == "" { "(none)" } else { "${view.focus} (external)" }
        }
        out_lines = if List.is_empty(view.outgoing) {
            ["  (none)"]
        } else {
            List.map(view.outgoing, |e| "  --[${e.relation}]--> [[${e.to}]]")
        }
        back_lines = if List.is_empty(view.backlinks) {
            ["  (none)"]
        } else {
            List.map(view.backlinks, |e| "  <--[${e.relation}]-- [[${e.from}]]")
        }
        jumps = jump_targets(view)
        jump_line = if List.is_empty(jumps) {
            "JUMP (none)"
        } else {
            "JUMP ${Str.join_with(List.map(jumps, |j| "[[${j}]]"), " ")}"
        }
        lines = List.concat(
            [
                "GRAPH EXPLORER nodes=${U64.to_str(List.len(view.nodes))} edges=${U64.to_str(List.len(view.edges))}",
                "FOCUS ${focus_label}",
                "OUTGOING (${U64.to_str(List.len(view.outgoing))})",
            ],
            List.concat(
                out_lines,
                List.concat(
                    ["BACKLINKS (${U64.to_str(List.len(view.backlinks))})"],
                    List.concat(back_lines, [jump_line]),
                ),
            ),
        )
        Str.join_with(lines, "\n")
    }
}

# --- Unit tests ---

expect {
    nodes = [
        { id: "note:arch", kind: "note", label: "Architecture", source_app: "vault" },
        { id: "issue:ID-42", kind: "issue", label: "Goal collision", source_app: "issue-board" },
        { id: "page:roadmap", kind: "page", label: "Roadmap", source_app: "workspace-pages" },
    ]
    edges = [
        { from: "note:arch", to: "issue:ID-42", relation: "links_to" },
        { from: "page:roadmap", to: "note:arch", relation: "references" },
    ]
    view = GraphExplorer.explore(nodes, edges, "note:arch")
    rendered = GraphExplorer.render(view)
    List.len(view.outgoing) == 1
        and List.len(view.backlinks) == 1
        and GraphExplorer.jump_targets(view) == ["issue:ID-42", "page:roadmap"]
        and Str.contains(rendered, "FOCUS note:arch (note, vault): Architecture")
        and Str.contains(rendered, "--[links_to]--> [[issue:ID-42]]")
        and Str.contains(rendered, "<--[references]-- [[page:roadmap]]")
        and Str.contains(rendered, "JUMP [[issue:ID-42]] [[page:roadmap]]")
}

expect {
    view = GraphExplorer.explore([], [], "issue:MISSING")
    rendered = GraphExplorer.render(view)
    List.is_empty(GraphExplorer.jump_targets(view))
        and Str.contains(rendered, "FOCUS issue:MISSING (external)")
}
