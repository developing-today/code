import widgets.GraphExplorer

GraphExplorerConsumer := {}.{}

expect {
    nodes = [
        { id: "note:z1", kind: "note", label: "Zettel 1", source_app: "vault" },
        { id: "issue:ID-9", kind: "issue", label: "Board item", source_app: "issue-board" },
    ]
    edges = [
        { from: "note:z1", to: "issue:ID-9", relation: "links_to" },
    ]
    view = GraphExplorer.explore(nodes, edges, "issue:ID-9")
    List.is_empty(view.outgoing)
        and List.len(view.backlinks) == 1
        and GraphExplorer.jump_targets(view) == ["note:z1"]
        and Str.contains(GraphExplorer.render(view), "<--[links_to]-- [[note:z1]]")
}
