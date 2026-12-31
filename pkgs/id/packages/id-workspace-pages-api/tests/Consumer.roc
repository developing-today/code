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
    page = { id: "spec", title: "Platform Spec", parent_id: "root", uri: WorkspacePagesApi.page_uri("spec") }
    hint = WorkspacePagesApi.to_hint(page, AutoHints.Source.Atlas, "updated today")
    hint.ref == "page:spec" and hint.label == "Platform Spec" and hint.detail == "updated today"
}
