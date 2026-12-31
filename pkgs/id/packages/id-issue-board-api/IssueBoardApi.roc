import primitives.Primitives
import widgets.AutoHints

## Public cross-app contract for `issue-board` (formerly `jira`).
## Covers issue keys, workflow statuses, board URIs, legacy alias parsing,
## and `AutoHints` hint builders.
IssueBoardApi := {}.{
    Status := [Todo, Doing, Review, Done, Blocked].{}

    IssueRef := {
        key : Str,
        title : Str,
        status : Status,
        board_id : Str,
        uri : Str,
    }.{}

    status_tag : Status -> Str
    status_tag = |s| match s {
        Status.Todo => "todo"
        Status.Doing => "doing"
        Status.Review => "review"
        Status.Done => "done"
        Status.Blocked => "blocked"
    }

    parse_status : Str -> Try(Status, [UnknownStatus])
    parse_status = |raw| match Primitives.lower_ascii(Primitives.trim_ascii(raw)) {
        "todo" => Ok(Status.Todo)
        "doing" => Ok(Status.Doing)
        "in-progress" => Ok(Status.Doing)
        "review" => Ok(Status.Review)
        "done" => Ok(Status.Done)
        "blocked" => Ok(Status.Blocked)
        _ => Err(UnknownStatus)
    }

    ## Canonical issue URI: `id.issue-board/v1:issue:<key>`.
    issue_uri : Str -> Str
    issue_uri = |key| Primitives.canonical_uri("issue-board", "issue", key)

    ## Canonical board URI: `id.issue-board/v1:board:<board_id>`.
    board_uri : Str -> Str
    board_uri = |board_id| Primitives.canonical_uri("issue-board", "board", board_id)

    ## Parse an issue key from canonical URI, legacy `id.jira/v1:issue:...`, or `issue:KEY`.
    parse_issue_ref : Str -> Try(Str, [InvalidIssueRef])
    parse_issue_ref = |raw| {
        trimmed = Primitives.trim_ascii(raw)
        if Str.starts_with(trimmed, "issue:") {
            key = Primitives.trim_ascii(drop_prefix(trimmed, 6))
            if key == "" { Err(InvalidIssueRef) } else { Ok(key) }
        } else {
            match Primitives.parse_uri(trimmed) {
                Ok(ref) if ref.app_id == "issue-board" and ref.kind == "issue" => Ok(ref.id)
                _ => Err(InvalidIssueRef)
            }
        }
    }

    ## Build an `AutoHints.Hint` item for an issue.
    to_hint : IssueRef, AutoHints.Source -> AutoHints.Hint
    to_hint = |issue, source| {
        ref: "issue:${issue.key}",
        label: issue.title,
        source,
        detail: status_tag(issue.status),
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
    IssueBoardApi.issue_uri("ID-42") == "id.issue-board/v1:issue:ID-42"
        and IssueBoardApi.board_uri("main") == "id.issue-board/v1:board:main"
}

expect {
    IssueBoardApi.parse_issue_ref("id.issue-board/v1:issue:ID-9") == Ok("ID-9")
        and IssueBoardApi.parse_issue_ref("id.jira/v1:issue:ID-10") == Ok("ID-10")
        and IssueBoardApi.parse_issue_ref("issue:ID-11") == Ok("ID-11")
        and IssueBoardApi.parse_issue_ref("note:nope") == Err(InvalidIssueRef)
}

expect {
    issue = {
        key: "ID-42",
        title: "Add transclude engine",
        status: IssueBoardApi.Status.Doing,
        board_id: "core",
        uri: IssueBoardApi.issue_uri("ID-42"),
    }
    hint = IssueBoardApi.to_hint(issue, AutoHints.Source.Board)
    hint.ref == "issue:ID-42"
        and hint.detail == "doing"
        and (match IssueBoardApi.parse_status("IN-PROGRESS") { Ok(IssueBoardApi.Status.Doing) => Bool.True, _ => Bool.False })
}
