import workspace_pages_api.WorkspacePagesApi
import widgets.AutoHints

Consumer := {}.{}

expect {
    WorkspacePagesApi.page_uri("roadmap") == "id.workspace-pages/v1:page:roadmap"
        and WorkspacePagesApi.block_uri(" roadmap ", " b1 ") == "id.workspace-pages/v1:block:roadmap/b1"
        and WorkspacePagesApi.tree_uri("root") == "id.workspace-pages/v1:tree:root"
}

expect {
    WorkspacePagesApi.parse_page_ref("id.workspace-pages/v1:page:docs") == Ok("docs")
        and WorkspacePagesApi.parse_page_ref("id.notion/v1:page:legacy") == Ok("legacy")
        and WorkspacePagesApi.parse_page_ref("page:home") == Ok("home")
        and WorkspacePagesApi.parse_page_ref("page: ") == Err(InvalidPageRef)
        and WorkspacePagesApi.parse_page_ref("issue:ID-1") == Err(InvalidPageRef)
}

expect {
    page = { id: "spec", title: "Platform Spec [[note:arch]]", parent_id: "root", uri: WorkspacePagesApi.page_uri("spec") }
    hint = WorkspacePagesApi.to_hint(page, AutoHints.Source.Atlas, "updated today")
    rec = WorkspacePagesApi.to_graph_record(page)
    hint.ref == "page:spec"
        and hint.label == "Platform Spec [[note:arch]]"
        and hint.detail == "updated today"
        and WorkspacePagesApi.wikilink("spec") == "[[page:spec]]"
        and (match WorkspacePagesApi.parse_block_ref("id.notion/v1:block:spec/b1") {
            Ok(b) => b.page_id == "spec" and b.block_id == "b1" and b.uri == "id.workspace-pages/v1:block:spec/b1"
            Err(_) => Bool.False
        })
        and (match WorkspacePagesApi.parse_block_ref("block:spec/b2") {
            Ok(b) => b.page_id == "spec" and b.block_id == "b2"
            Err(_) => Bool.False
        })
        and Str.contains(rec, "id.workspace-pages/v1:page:spec\ttype\t\"page\"")
        and Str.contains(rec, "\tparent\t\"id.workspace-pages/v1:page:root\"")
        and Str.contains(rec, "\tlinks_to\t\"note:arch\"")
}

