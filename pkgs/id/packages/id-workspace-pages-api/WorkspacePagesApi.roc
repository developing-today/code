import primitives.Primitives
import widgets.AutoHints

## Public cross-app contract for `workspace-pages` (formerly `notion`).
## Covers page refs, block refs, tree URIs, legacy alias parsing, and `AutoHints`.
WorkspacePagesApi := {}.{
    PageRef := {
        id : Str,
        title : Str,
        parent_id : Str,
        uri : Str,
    }.{}

    BlockRef := {
        page_id : Str,
        block_id : Str,
        uri : Str,
    }.{}

    ## Canonical page URI: `id.workspace-pages/v1:page:<id>`.
    page_uri : Str -> Str
    page_uri = |id| Primitives.canonical_uri("workspace-pages", "page", id)

    ## Canonical block URI: `id.workspace-pages/v1:block:<page_id>/<block_id>`.
    block_uri : Str, Str -> Str
    block_uri = |page_id, block_id| {
        Primitives.canonical_uri("workspace-pages", "block", "${Primitives.trim_ascii(page_id)}/${Primitives.trim_ascii(block_id)}")
    }

    ## Canonical tree URI: `id.workspace-pages/v1:tree:<root_id>`.
    tree_uri : Str -> Str
    tree_uri = |root_id| Primitives.canonical_uri("workspace-pages", "tree", root_id)

    ## Parse a page ID from canonical URI, legacy `id.notion/v1:page:...`, or `page:ID`.
    parse_page_ref : Str -> Try(Str, [InvalidPageRef])
    parse_page_ref = |raw| {
        trimmed = Primitives.trim_ascii(raw)
        if Str.starts_with(trimmed, "page:") {
            id = Primitives.trim_ascii(drop_prefix(trimmed, 5))
            if id == "" { Err(InvalidPageRef) } else { Ok(id) }
        } else {
            match Primitives.parse_uri(trimmed) {
                Ok(ref) if ref.app_id == "workspace-pages" and ref.kind == "page" => Ok(ref.id)
                _ => Err(InvalidPageRef)
            }
        }
    }

    ## Format a wikilink targeting a workspace page (`[[page:<id>]]`).
    wikilink : Str -> Str
    wikilink = |id| "[[page:${Primitives.trim_ascii(id)}]]"

    ## Parse a block ref from canonical URI (`id.workspace-pages/v1:block:<page>/<block>`),
    ## legacy `id.notion/v1:block:...`, or shorthand `block:<page>/<block>`.
    parse_block_ref : Str -> Try(BlockRef, [InvalidBlockRef])
    parse_block_ref = |raw| {
        trimmed = Primitives.trim_ascii(raw)
        pair_try =
            if Str.starts_with(trimmed, "block:") {
                Ok(Primitives.trim_ascii(drop_prefix(trimmed, 6)))
            } else {
                match Primitives.parse_uri(trimmed) {
                    Ok(ref) if ref.app_id == "workspace-pages" and ref.kind == "block" => Ok(ref.id)
                    _ => Err(InvalidBlockRef)
                }
            }
        match pair_try {
            Err(_) => Err(InvalidBlockRef)
            Ok(pair_str) => match Str.split_first(pair_str, "/") {
                Err(_) => Err(InvalidBlockRef)
                Ok({ before: pid_raw, after: bid_raw }) => {
                    pid = Primitives.trim_ascii(pid_raw)
                    bid = Primitives.trim_ascii(bid_raw)
                    if pid == "" or bid == "" {
                        Err(InvalidBlockRef)
                    } else {
                        Ok({ page_id: pid, block_id: bid, uri: block_uri(pid, bid) })
                    }
                }
            }
        }
    }

    ## Emit newline-delimited ID-graph triples (`subject\tpredicate\tjson_value`)
    ## for a workspace page, including optional `parent` and `[[...]]` title links.
    to_graph_record : PageRef -> Str
    to_graph_record = |page| {
        subject = if Primitives.trim_ascii(page.uri) == "" { page_uri(page.id) } else { Primitives.trim_ascii(page.uri) }
        base = [
            Primitives.graph_triple(subject, "type", Primitives.json_quote("page")),
            Primitives.graph_triple(subject, "ref", Primitives.json_quote("page:${page.id}")),
            Primitives.graph_triple(subject, "title", Primitives.json_quote(page.title)),
        ]
        parent_lines =
            if Primitives.trim_ascii(page.parent_id) == "" {
                []
            } else {
                [Primitives.graph_triple(subject, "parent", Primitives.json_quote(page_uri(page.parent_id)))]
            }
        link_lines = List.map(Primitives.extract_refs(page.title), |tgt| {
            Primitives.graph_triple(subject, "links_to", Primitives.json_quote(tgt))
        })
        Str.join_with(List.concat(base, List.concat(parent_lines, link_lines)), "\n")
    }

    ## Build an `AutoHints.Hint` item for a workspace page.
    to_hint : PageRef, AutoHints.Source, Str -> AutoHints.Hint
    to_hint = |page, source, detail| {
        ref: "page:${page.id}",
        label: page.title,
        source,
        detail,
    }
}

drop_prefix : Str, U64 -> Str
drop_prefix = |text, count| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    if count >= len {
        ""
    } else {
        match Str.from_utf8(List.sublist(bytes, { start: count, len: len - count })) {
            Ok(s) => s
            Err(_) => ""
        }
    }
}

# --- Unit tests ---

expect {
    WorkspacePagesApi.page_uri("roadmap") == "id.workspace-pages/v1:page:roadmap"
        and WorkspacePagesApi.block_uri("roadmap", "b1") == "id.workspace-pages/v1:block:roadmap/b1"
        and WorkspacePagesApi.tree_uri("root") == "id.workspace-pages/v1:tree:root"
        and WorkspacePagesApi.wikilink("roadmap") == "[[page:roadmap]]"
}

expect {
    WorkspacePagesApi.parse_page_ref("id.workspace-pages/v1:page:docs") == Ok("docs")
        and WorkspacePagesApi.parse_page_ref("id.notion/v1:page:legacy") == Ok("legacy")
        and WorkspacePagesApi.parse_page_ref("page:home") == Ok("home")
        and WorkspacePagesApi.parse_page_ref("issue:ID-1") == Err(InvalidPageRef)
        and (match WorkspacePagesApi.parse_block_ref("id.notion/v1:block:docs/b2") {
            Ok(br) => br.page_id == "docs" and br.block_id == "b2" and br.uri == "id.workspace-pages/v1:block:docs/b2"
            Err(_) => Bool.False
        })
        and (match WorkspacePagesApi.parse_block_ref("block:home/b1") {
            Ok(br) => br.page_id == "home" and br.block_id == "b1"
            Err(_) => Bool.False
        })
        and (match WorkspacePagesApi.parse_block_ref("block:no-slash") {
            Err(InvalidBlockRef) => Bool.True
            Ok(_) => Bool.False
        })
}

expect {
    page = { id: "spec", title: "Platform Spec [[issue:ID-1]]", parent_id: "root", uri: WorkspacePagesApi.page_uri("spec") }
    hint = WorkspacePagesApi.to_hint(page, AutoHints.Source.Atlas, "updated today")
    rec = WorkspacePagesApi.to_graph_record(page)
    hint.ref == "page:spec"
        and (match hint.source { AutoHints.Source.Atlas => Bool.True, _ => Bool.False })
        and Str.contains(rec, "id.workspace-pages/v1:page:spec\ttype\t\"page\"")
        and Str.contains(rec, "\tparent\t\"id.workspace-pages/v1:page:root\"")
        and Str.contains(rec, "\tlinks_to\t\"issue:ID-1\"")
}
