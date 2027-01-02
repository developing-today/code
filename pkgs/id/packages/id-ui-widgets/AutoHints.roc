## Zero-dependency pop-up auto-hint widget for cross-app `[[ref]]` completion.
## Any Roc app can feed cached objects, cross-device activity logs, Atlas Search
## hits, graph nodes, and board items into `suggest` and render the popup.
AutoHints := {}.{
    Source := [Cache, Activity, Atlas, Graph, Board].{}
    Hint := { ref : Str, label : Str, source : Source, detail : Str }.{}
    Trigger := { active : Bool, kind : Str, query : Str }.{}
    Suggestion := { trigger : Trigger, items : List(Hint) }.{}

    source_tag : Source -> Str
    source_tag = |source| match source {
        Source.Cache => "cache"
        Source.Activity => "activity"
        Source.Atlas => "atlas"
        Source.Graph => "graph"
        Source.Board => "board"
    }

    source_rank : Source -> U64
    source_rank = |source| match source {
        Source.Cache => 0
        Source.Activity => 1
        Source.Atlas => 2
        Source.Graph => 3
        Source.Board => 4
    }

    ## Detect an open `[[...` trigger at the end of `buffer` (no closing `]]`).
    ## Parses optional kind prefix (`[[issue:ID-` -> kind="issue", query="ID-").
    detect_trigger : Str -> Trigger
    detect_trigger = |buffer| {
        bytes = Str.to_utf8(buffer)
        match find_last_open_bracket(bytes, List.len(bytes)) {
            Err(_) => { active: Bool.False, kind: "", query: "" }
            Ok(start_idx) => {
                tail = List.sublist(bytes, { start: start_idx, len: List.len(bytes) - start_idx })
                if has_close_bracket(tail) or has_newline(tail) {
                    { active: Bool.False, kind: "", query: "" }
                } else {
                    match find_first_colon(tail, 0) {
                        Ok(colon_idx) => {
                            kind_str = lower_ascii(bytes_to_str(List.sublist(tail, { start: 0, len: colon_idx })))
                            query_str = bytes_to_str(List.sublist(tail, { start: colon_idx + 1, len: List.len(tail) - colon_idx - 1 }))
                            { active: Bool.True, kind: kind_str, query: query_str }
                        }
                        Err(_) => {
                            { active: Bool.True, kind: "", query: bytes_to_str(tail) }
                        }
                    }
                }
            }
        }
    }

    ## Filter, priority-order, deduplicate by `ref`, and cap candidates for `buffer`.
    ## If `buffer` has no open `[[`, returns an inactive trigger and empty items.
    suggest : Str, List(Hint), U64 -> Suggestion
    suggest = |buffer, candidates, limit| {
        trigger = detect_trigger(buffer)
        if !trigger.active or limit == 0 {
            { trigger, items: [] }
        } else {
            items = rank_and_filter(trigger, candidates, limit)
            { trigger, items }
        }
    }

    ## Direct query without requiring an open `[[` delimiter (used by `hints <query>` commands).
    suggest_query : Str, Str, List(Hint), U64 -> Suggestion
    suggest_query = |kind, query, candidates, limit| {
        trigger = { active: Bool.True, kind: lower_ascii(kind), query }
        if limit == 0 {
            { trigger, items: [] }
        } else {
            { trigger, items: rank_and_filter(trigger, candidates, limit) }
        }
    }

    ## Render a plain-text popup overlay showing each hint with its source tag.
    render_popup : Suggestion -> Str
    render_popup = |suggestion| {
        if !suggestion.trigger.active {
            "HINTS inactive"
        } else if List.is_empty(suggestion.items) {
            "HINTS empty query=${suggestion.trigger.query}"
        } else {
            header = if suggestion.trigger.kind == "" {
                "HINTS (${U64.to_str(List.len(suggestion.items))}) for [[${suggestion.trigger.query}:"
            } else {
                "HINTS (${U64.to_str(List.len(suggestion.items))}) for [[${suggestion.trigger.kind}:${suggestion.trigger.query}:"
            }
            lines = List.map(suggestion.items, |h| {
                tag = source_tag(h.source)
                if h.detail == "" {
                    "  [[${h.ref}]] ${h.label} [${tag}]"
                } else {
                    "  [[${h.ref}]] ${h.label} [${tag}] — ${h.detail}"
                }
            })
            Str.join_with(List.concat([header], lines), "\n")
        }
    }
}

rank_and_filter : AutoHints.Trigger, List(AutoHints.Hint), U64 -> List(AutoHints.Hint)
rank_and_filter = |trigger, candidates, limit| {
    q = lower_ascii(trigger.query)
    kind_prefix = if trigger.kind == "" { "" } else { "${trigger.kind}:" }
    matched = List.keep_if(candidates, |h| {
        ref_l = lower_ascii(h.ref)
        label_l = lower_ascii(h.label)
        detail_l = lower_ascii(h.detail)
        kind_ok = kind_prefix == "" or Str.starts_with(ref_l, kind_prefix)
        query_ok = q == "" or Str.contains(ref_l, q) or Str.contains(label_l, q) or Str.contains(detail_l, q)
        kind_ok and query_ok
    })
    ordered = List.concat(
        List.keep_if(matched, |h| AutoHints.source_rank(h.source) == 0),
        List.concat(
            List.keep_if(matched, |h| AutoHints.source_rank(h.source) == 1),
            List.concat(
                List.keep_if(matched, |h| AutoHints.source_rank(h.source) == 2),
                List.concat(
                    List.keep_if(matched, |h| AutoHints.source_rank(h.source) == 3),
                    List.keep_if(matched, |h| AutoHints.source_rank(h.source) == 4),
                ),
            ),
        ),
    )
    deduped = List.fold(ordered, [], |acc, h| {
        if List.any(acc, |existing| existing.ref == h.ref) {
            acc
        } else {
            List.append(acc, h)
        }
    })
    List.take_first(deduped, limit)
}

find_last_open_bracket : List(U8), U64 -> Try(U64, [NotFound])
find_last_open_bracket = |bytes, end| {
    if end < 2 {
        Err(NotFound)
    } else {
        i = end - 2
        b0 = byte_at(bytes, i)
        b1 = byte_at(bytes, i + 1)
        if b0 == 91 and b1 == 91 {
            Ok(end)
        } else {
            find_last_open_bracket(bytes, end - 1)
        }
    }
}

has_close_bracket : List(U8) -> Bool
has_close_bracket = |bytes| has_close_bracket_at(bytes, 0, List.len(bytes))

has_close_bracket_at : List(U8), U64, U64 -> Bool
has_close_bracket_at = |bytes, i, len| {
    if i + 1 >= len {
        Bool.False
    } else if byte_at(bytes, i) == 93 and byte_at(bytes, i + 1) == 93 {
        Bool.True
    } else {
        has_close_bracket_at(bytes, i + 1, len)
    }
}

has_newline : List(U8) -> Bool
has_newline = |bytes| List.any(bytes, |b| b == 10 or b == 13)

find_first_colon : List(U8), U64 -> Try(U64, [NotFound])
find_first_colon = |bytes, i| {
    if i >= List.len(bytes) {
        Err(NotFound)
    } else if byte_at(bytes, i) == 58 {
        Ok(i)
    } else {
        find_first_colon(bytes, i + 1)
    }
}

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| match List.get(bytes, idx) {
    Ok(b) => b
    Err(_) => 0
}

lower_ascii : Str -> Str
lower_ascii = |text| {
    out = List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
    bytes_to_str(out)
}

bytes_to_str : List(U8) -> Str
bytes_to_str = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

# --- Unit tests ---

expect {
    t = AutoHints.detect_trigger("See [[issue:ID-4")
    t.active and t.kind == "issue" and t.query == "ID-4"
}

expect {
    t = AutoHints.detect_trigger("Closed [[issue:ID-4]] done")
    !t.active
}

expect {
    hints = [
        { ref: "issue:ID-42", label: "Fix goal collision", source: AutoHints.Source.Board, detail: "doing" },
        { ref: "issue:ID-42", label: "Fix goal collision", source: AutoHints.Source.Cache, detail: "cached 1m ago" },
        { ref: "page:goals", label: "Soccer pitch spec", source: AutoHints.Source.Atlas, detail: "atlas hit" },
        { ref: "note:arch", label: "Architecture", source: AutoHints.Source.Activity, detail: "laptop" },
    ]
    res = AutoHints.suggest("Linking [[issue:ID", hints, 5)
    popup = AutoHints.render_popup(res)
    List.len(res.items) == 1
        and Str.contains(popup, "[[issue:ID-42]]")
        and Str.contains(popup, "[cache]")
}

expect {
    hints = [
        { ref: "note:a", label: "Alpha", source: AutoHints.Source.Graph, detail: "" },
        { ref: "note:b", label: "Alpha backup", source: AutoHints.Source.Cache, detail: "hot" },
        { ref: "note:c", label: "Alpha log", source: AutoHints.Source.Activity, detail: "phone" },
    ]
    res = AutoHints.suggest_query("note", "alpha", hints, 2)
    List.map(res.items, |h| h.ref) == ["note:b", "note:c"]
}
