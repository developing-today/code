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
}

expect {
    WorkspacePagesApi.parse_page_ref("id.workspace-pages/v1:page:docs") == Ok("docs")
        and WorkspacePagesApi.parse_page_ref("id.notion/v1:page:legacy") == Ok("legacy")
        and WorkspacePagesApi.parse_page_ref("page:home") == Ok("home")
        and WorkspacePagesApi.parse_page_ref("issue:ID-1") == Err(InvalidPageRef)
}

expect {
    page = { id: "spec", title: "Platform Spec", parent_id: "root", uri: WorkspacePagesApi.page_uri("spec") }
    hint = WorkspacePagesApi.to_hint(page, AutoHints.Source.Atlas, "updated today")
    hint.ref == "page:spec" and (match hint.source { AutoHints.Source.Atlas => Bool.True, _ => Bool.False })
}
