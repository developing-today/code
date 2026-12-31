import widgets.AutoHints

AutoHintsConsumer := {}.{}

expect {
    hints = [
        { ref: "issue:ID-7", label: "Wire graph hints", source: AutoHints.Source.Board, detail: "todo" },
        { ref: "issue:ID-7", label: "Wire graph hints", source: AutoHints.Source.Cache, detail: "recent" },
        { ref: "page:spec", label: "Graph spec", source: AutoHints.Source.Atlas, detail: "atlas" },
    ]
    res = AutoHints.suggest("Ref [[issue:ID", hints, 3)
    res.trigger.active and List.len(res.items) == 1 and Str.contains(AutoHints.render_popup(res), "[cache]")
}

expect {
    t = AutoHints.detect_trigger("No bracket here")
    !t.active and List.is_empty(AutoHints.suggest("No bracket here", [], 5).items)
}
