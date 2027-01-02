import issue_board_api.IssueBoardApi
import widgets.AutoHints

Consumer := {}.{}

expect {
    IssueBoardApi.status_tag(IssueBoardApi.Status.Todo) == "todo"
        and IssueBoardApi.status_tag(IssueBoardApi.Status.Doing) == "doing"
        and IssueBoardApi.status_tag(IssueBoardApi.Status.Review) == "review"
        and IssueBoardApi.status_tag(IssueBoardApi.Status.Done) == "done"
        and IssueBoardApi.status_tag(IssueBoardApi.Status.Blocked) == "blocked"
        and (match IssueBoardApi.parse_status(" IN-PROGRESS ") { Ok(IssueBoardApi.Status.Doing) => Bool.True, _ => Bool.False })
        and (match IssueBoardApi.parse_status("unknown") { Err(UnknownStatus) => Bool.True, _ => Bool.False })
}

expect {
    IssueBoardApi.issue_uri("ID-42") == "id.issue-board/v1:issue:ID-42"
        and IssueBoardApi.board_uri("main") == "id.issue-board/v1:board:main"
        and IssueBoardApi.parse_issue_ref("id.issue-board/v1:issue:ID-9") == Ok("ID-9")
        and IssueBoardApi.parse_issue_ref("id.jira/v1:issue:ID-10") == Ok("ID-10")
        and IssueBoardApi.parse_issue_ref("issue:ID-11") == Ok("ID-11")
        and IssueBoardApi.parse_issue_ref("issue:") == Err(InvalidIssueRef)
        and IssueBoardApi.parse_issue_ref("note:nope") == Err(InvalidIssueRef)
}

expect {
    issue = {
        key: "ID-42",
        title: "Add transclude engine [[note:arch]]",
        status: IssueBoardApi.Status.Review,
        board_id: "core",
        uri: IssueBoardApi.issue_uri("ID-42"),
    }
    hint = IssueBoardApi.to_hint(issue, AutoHints.Source.Board)
    rec = IssueBoardApi.to_graph_record(issue)
    hint.ref == "issue:ID-42"
        and hint.label == "Add transclude engine [[note:arch]]"
        and hint.detail == "review"
        and IssueBoardApi.wikilink("ID-42") == "[[issue:ID-42]]"
        and IssueBoardApi.parse_board_ref("id.jira/v1:board:core") == Ok("core")
        and IssueBoardApi.parse_board_ref("board:core") == Ok("core")
        and Str.contains(rec, "id.issue-board/v1:issue:ID-42\ttype\t\"issue\"")
        and Str.contains(rec, "\tboard\t\"id.issue-board/v1:board:core\"")
        and Str.contains(rec, "\tlinks_to\t\"note:arch\"")
}

