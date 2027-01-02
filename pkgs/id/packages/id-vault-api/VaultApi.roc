import primitives.Primitives
import widgets.AutoHints

## Public cross-app contract for `vault` (formerly `obsidian`).
## Covers note refs, wikilinks (`[[note:id]]`), embeds (`![[note:id]]`), and
## `AutoHints` hint builders.
VaultApi := {}.{
    NoteRef := {
        id : Str,
        title : Str,
        uri : Str,
    }.{}

    NoteLink := {
        target_id : Str,
        embed : Bool,
        raw : Str,
    }.{}

    CrossAppRef : {
        app_id : Str,
        kind : Str,
        id : Str,
        uri : Str,
        raw : Str,
    }

    ## Canonical note URI: `id.vault/v1:note:<id>`.
    note_uri : Str -> Str
    note_uri = |id| Primitives.canonical_uri("vault", "note", id)

    ## Format a wikilink targeting a vault note.
    wikilink : Str -> Str
    wikilink = |id| "[[note:${Primitives.trim_ascii(id)}]]"

    ## Format a transclusion embed targeting a vault note.
    embed_link : Str -> Str
    embed_link = |id| "![[note:${Primitives.trim_ascii(id)}]]"

    ## Parse a note ref from canonical URI (`id.vault/v1:note:...`), legacy alias
    ## (`id.obsidian/v1:note:...`), or shorthand (`note:...`).
    parse_note_ref : Str -> Try(Str, [InvalidNoteRef])
    parse_note_ref = |raw| {
        trimmed = Primitives.trim_ascii(raw)
        if Str.starts_with(trimmed, "note:") {
            id = Primitives.trim_ascii(drop_prefix(trimmed, 5))
            if id == "" { Err(InvalidNoteRef) } else { Ok(id) }
        } else {
            match Primitives.parse_uri(trimmed) {
                Ok(ref) if ref.app_id == "vault" and ref.kind == "note" => Ok(ref.id)
                _ => Err(InvalidNoteRef)
            }
        }
    }

    ## Extract all unescaped `[[...]]` wikilinks and `![[...]]` embeds from note text.
    extract_note_links : Str -> List(NoteLink)
    extract_note_links = |body| {
        bytes = Str.to_utf8(body)
        scan_note_links(bytes, 0, List.len(bytes), [])
    }

    ## Extract deduplicated canonical cross-app references from `[[...]]`, `![[...]]`,
    ## and `@ref(target="...")` directives in a vault note body.
    ## Normalizes legacy aliases (`obsidian`, `jira`, `notion`, `phpbb`, `twitter`,
    ## `instagram`, `pastebin`) and shorthand prefixes (`issue:`, `note:`, `page:`, `qotd:`, etc.).
    extract_cross_app_refs : Str -> List(CrossAppRef)
    extract_cross_app_refs = |body| {
        bracket_targets = Primitives.extract_refs(body)
        at_targets = scan_at_ref_targets(Str.to_utf8(body), 0, List.len(Str.to_utf8(body)), [])
        all_raw = List.concat(bracket_targets, at_targets)
        List.fold(all_raw, [], |acc, raw_target| {
            match classify_ref_target(raw_target) {
                Err(_) => acc
                Ok(classified) =>
                    if List.any(acc, |existing| existing.uri == classified.uri) {
                        acc
                    } else {
                        List.append(acc, classified)
                    }
            }
        })
    }

    ## Emit newline-delimited ID-graph triples (`subject\tpredicate\tjson_value`)
    ## for a vault note and its outgoing links.
    to_graph_record : NoteRef, List(Str) -> Str
    to_graph_record = |note, links| {
        subject = if Primitives.trim_ascii(note.uri) == "" { note_uri(note.id) } else { Primitives.trim_ascii(note.uri) }
        base = [
            Primitives.graph_triple(subject, "type", Primitives.json_quote("note")),
            Primitives.graph_triple(subject, "ref", Primitives.json_quote("note:${note.id}")),
            Primitives.graph_triple(subject, "title", Primitives.json_quote(note.title)),
            Primitives.graph_triple(subject, "link_count", U64.to_str(List.len(links))),
        ]
        edge_lines = List.map(links, |tgt| Primitives.graph_triple(subject, "links_to", Primitives.json_quote(tgt)))
        Str.join_with(List.concat(base, edge_lines), "\n")
    }

    ## Build an `AutoHints.Hint` item for a vault note.
    to_hint : NoteRef, AutoHints.Source, Str -> AutoHints.Hint
    to_hint = |note, source, detail| {
        ref: "note:${note.id}",
        label: note.title,
        source,
        detail,
    }
}

classify_ref_target : Str -> Try(VaultApi.CrossAppRef, [InvalidRef])
classify_ref_target = |raw| {
    # Strip optional pipe-delimited alias/args (e.g. `note:arch|sha=abc`).
    base_part = match Str.split_first(raw, "|") {
        Ok(parts) => Primitives.trim_ascii(parts.before)
        Err(_) => Primitives.trim_ascii(raw)
    }
    if base_part == "" {
        Err(InvalidRef)
    } else if Str.starts_with(base_part, "id.") {
        match Primitives.parse_uri(base_part) {
            Ok(parsed) => Ok({
                app_id: parsed.app_id,
                kind: parsed.kind,
                id: parsed.id,
                uri: parsed.canonical,
                raw: base_part,
            })
            Err(_) => Err(InvalidRef)
        }
    } else {
        match Str.split_first(base_part, ":") {
            Err(_) => Ok({
                app_id: "vault",
                kind: "note",
                id: base_part,
                uri: Primitives.canonical_uri("vault", "note", base_part),
                raw: base_part,
            })
            Ok({ before: prefix_raw, after: id_raw }) => {
                clean_id = Primitives.trim_ascii(id_raw)
                if clean_id == "" {
                    Err(InvalidRef)
                } else {
                    match shorthand_app_kind(Primitives.lower_ascii(Primitives.trim_ascii(prefix_raw))) {
                        Ok({ app_id, kind }) => Ok({
                            app_id,
                            kind,
                            id: clean_id,
                            uri: Primitives.canonical_uri(app_id, kind, clean_id),
                            raw: base_part,
                        })
                        Err(_) => {
                            # Support `<app>:<kind>:<id>` shorthand (e.g. `forums:thread:42`).
                            match Str.split_first(clean_id, ":") {
                                Ok({ before: sub_kind, after: sub_id }) => {
                                    ck = Primitives.lower_ascii(Primitives.trim_ascii(sub_kind))
                                    ci = Primitives.trim_ascii(sub_id)
                                    capp = Primitives.canonical_app_id(prefix_raw)
                                    if capp == "" or ck == "" or ci == "" {
                                        Err(InvalidRef)
                                    } else {
                                        Ok({
                                            app_id: capp,
                                            kind: ck,
                                            id: ci,
                                            uri: Primitives.canonical_uri(capp, ck, ci),
                                            raw: base_part,
                                        })
                                    }
                                }
                                Err(_) => Err(InvalidRef)
                            }
                        }
                    }
                }
            }
        }
    }
}

shorthand_app_kind : Str -> Try({ app_id : Str, kind : Str }, [UnknownPrefix])
shorthand_app_kind = |prefix| match prefix {
    "note" => Ok({ app_id: "vault", kind: "note" })
    "issue" => Ok({ app_id: "issue-board", kind: "issue" })
    "board" => Ok({ app_id: "issue-board", kind: "board" })
    "page" => Ok({ app_id: "workspace-pages", kind: "page" })
    "block" => Ok({ app_id: "workspace-pages", kind: "block" })
    "qotd" => Ok({ app_id: "qotd", kind: "daily" })
    "thread" => Ok({ app_id: "forums", kind: "thread" })
    "post" => Ok({ app_id: "microblog", kind: "post" })
    "channel" => Ok({ app_id: "irc", kind: "channel" })
    "photo" => Ok({ app_id: "photo-feed", kind: "photo" })
    "contact" => Ok({ app_id: "contacts", kind: "contact" })
    "bookmark" => Ok({ app_id: "bookmarks", kind: "bookmark" })
    "item" => Ok({ app_id: "checklist", kind: "item" })
    "timer" => Ok({ app_id: "timers", kind: "timer" })
    "event" => Ok({ app_id: "cal-personal", kind: "event" })
    _ => Err(UnknownPrefix)
}

scan_note_links : List(U8), U64, U64, List(VaultApi.NoteLink) -> List(VaultApi.NoteLink)
scan_note_links = |bytes, i, len, acc| {
    if i + 3 >= len {
        acc
    } else if byte_at(bytes, i) == 33 and byte_at(bytes, i + 1) == 91 and byte_at(bytes, i + 2) == 91 {
        if i > 0 and byte_at(bytes, i - 1) == 92 {
            scan_note_links(bytes, i + 3, len, acc)
        } else {
            match find_close_brackets(bytes, i + 3, len) {
                Ok(close_idx) => {
                    raw = slice_bytes(bytes, i, close_idx + 2 - i)
                    inner = Primitives.trim_ascii(slice_bytes(bytes, i + 3, close_idx - (i + 3)))
                    next_acc = if inner == "" { acc } else { List.append(acc, { target_id: inner, embed: Bool.True, raw }) }
                    scan_note_links(bytes, close_idx + 2, len, next_acc)
                }
                Err(_) => acc
            }
        }
    } else if byte_at(bytes, i) == 91 and byte_at(bytes, i + 1) == 91 {
        if i > 0 and byte_at(bytes, i - 1) == 92 {
            scan_note_links(bytes, i + 2, len, acc)
        } else {
            match find_close_brackets(bytes, i + 2, len) {
                Ok(close_idx) => {
                    raw = slice_bytes(bytes, i, close_idx + 2 - i)
                    inner = Primitives.trim_ascii(slice_bytes(bytes, i + 2, close_idx - (i + 2)))
                    next_acc = if inner == "" { acc } else { List.append(acc, { target_id: inner, embed: Bool.False, raw }) }
                    scan_note_links(bytes, close_idx + 2, len, next_acc)
                }
                Err(_) => acc
            }
        }
    } else {
        scan_note_links(bytes, i + 1, len, acc)
    }
}

scan_at_ref_targets : List(U8), U64, U64, List(Str) -> List(Str)
scan_at_ref_targets = |bytes, i, len, acc| {
    if i + 13 >= len {
        acc
    } else if starts_with_pattern(bytes, i, [64, 114, 101, 102, 40]) {
        if i > 0 and byte_at(bytes, i - 1) == 92 {
            scan_at_ref_targets(bytes, i + 5, len, acc)
        } else {
            match find_byte(bytes, i + 5, len, 41) {
                Err(_) => acc
                Ok(close_paren) => {
                    inner = slice_bytes(bytes, i + 5, close_paren - (i + 5))
                    next_acc = match Str.split_first(inner, "target=\"") {
                        Err(_) => acc
                        Ok(after_t) => match Str.split_first(after_t.after, "\"") {
                            Err(_) => acc
                            Ok(val_part) =>
                                if Primitives.trim_ascii(val_part.before) == "" {
                                    acc
                                } else {
                                    List.append(acc, Primitives.trim_ascii(val_part.before))
                                }
                        }
                    }
                    scan_at_ref_targets(bytes, close_paren + 1, len, next_acc)
                }
            }
        }
    } else {
        scan_at_ref_targets(bytes, i + 1, len, acc)
    }
}

find_close_brackets : List(U8), U64, U64 -> Try(U64, [NotFound])
find_close_brackets = |bytes, i, len| {
    if i + 1 >= len {
        Err(NotFound)
    } else {
        b = byte_at(bytes, i)
        if b == 10 or b == 13 {
            Err(NotFound)
        } else if b == 93 and byte_at(bytes, i + 1) == 93 {
            Ok(i)
        } else {
            find_close_brackets(bytes, i + 1, len)
        }
    }
}

find_byte : List(U8), U64, U64, U8 -> Try(U64, [NotFound])
find_byte = |bytes, i, len, needle| {
    if i >= len {
        Err(NotFound)
    } else if byte_at(bytes, i) == needle {
        Ok(i)
    } else if byte_at(bytes, i) == 10 or byte_at(bytes, i) == 13 {
        Err(NotFound)
    } else {
        find_byte(bytes, i + 1, len, needle)
    }
}

starts_with_pattern : List(U8), U64, List(U8) -> Bool
starts_with_pattern = |bytes, i, pat| {
    plen = List.len(pat)
    if i + plen > List.len(bytes) {
        Bool.False
    } else {
        pattern_match(bytes, i, pat, 0, plen)
    }
}

pattern_match : List(U8), U64, List(U8), U64, U64 -> Bool
pattern_match = |bytes, i, pat, j, plen| {
    if j >= plen {
        Bool.True
    } else if byte_at(bytes, i + j) != byte_at(pat, j) {
        Bool.False
    } else {
        pattern_match(bytes, i, pat, j + 1, plen)
    }
}

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| match List.get(bytes, idx) {
    Ok(b) => b
    Err(_) => 0
}

slice_bytes : List(U8), U64, U64 -> Str
slice_bytes = |bytes, start, count| match Str.from_utf8(List.sublist(bytes, { start, len: count })) {
    Ok(s) => s
    Err(_) => ""
}

drop_prefix : Str, U64 -> Str
drop_prefix = |text, count| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    if count >= len {
        ""
    } else {
        slice_bytes(bytes, count, len - count)
    }
}

# --- Unit tests ---

expect {
    VaultApi.note_uri("arch-overview") == "id.vault/v1:note:arch-overview"
        and VaultApi.wikilink("arch-overview") == "[[note:arch-overview]]"
        and VaultApi.embed_link("arch-overview") == "![[note:arch-overview]]"
}

expect {
    VaultApi.parse_note_ref("id.vault/v1:note:daily") == Ok("daily")
        and VaultApi.parse_note_ref("id.obsidian/v1:note:legacy") == Ok("legacy")
        and VaultApi.parse_note_ref("note:quick") == Ok("quick")
        and VaultApi.parse_note_ref("id.issue-board/v1:issue:ID-1") == Err(InvalidNoteRef)
}

expect {
    body = "See [[issue:ID-42]], ![[note:arch|sha=abc]], [[id.jira/v1:issue:ID-42]], [[id.notion/v1:page:spec]], and @ref(target=\"id.qotd/v1:daily:2026-12-31\")"
    refs = VaultApi.extract_cross_app_refs(body)
    uris = List.map(refs, |r| r.uri)
    links = VaultApi.extract_note_links("Link [[note:a]] and embed ![[note:b]] plus \\[[esc]]")
    uris == [
        "id.issue-board/v1:issue:ID-42",
        "id.vault/v1:note:arch",
        "id.workspace-pages/v1:page:spec",
        "id.qotd/v1:daily:2026-12-31",
    ]
        and List.len(links) == 2
        and (match List.get(links, 0) { Ok(l0) => !l0.embed and l0.target_id == "note:a", Err(_) => Bool.False })
        and (match List.get(links, 1) { Ok(l1) => l1.embed and l1.target_id == "note:b", Err(_) => Bool.False })
}

expect {
    note = { id: "zettel-1", title: "Zettel Architecture", uri: VaultApi.note_uri("zettel-1") }
    hint = VaultApi.to_hint(note, AutoHints.Source.Graph, "2 backlinks")
    rec = VaultApi.to_graph_record(note, ["issue:ID-42", "note:arch"])
    hint.ref == "note:zettel-1"
        and hint.label == "Zettel Architecture"
        and Str.contains(rec, "id.vault/v1:note:zettel-1\ttype\t\"note\"")
        and Str.contains(rec, "\tlinks_to\t\"issue:ID-42\"")
        and Str.contains(rec, "\tlink_count\t2")
}
