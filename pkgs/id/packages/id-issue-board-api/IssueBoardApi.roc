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

    ## Format a wikilink targeting an issue (`[[issue:<key>]]`).
    wikilink : Str -> Str
    wikilink = |key| "[[issue:${Primitives.trim_ascii(key)}]]"

    ## Parse a board ID from canonical URI, legacy `id.jira/v1:board:...`, or `board:ID`.
    parse_board_ref : Str -> Try(Str, [InvalidBoardRef])
    parse_board_ref = |raw| {
        trimmed = Primitives.trim_ascii(raw)
        if Str.starts_with(trimmed, "board:") {
            bid = Primitives.trim_ascii(drop_prefix(trimmed, 6))
            if bid == "" { Err(InvalidBoardRef) } else { Ok(bid) }
        } else {
            match Primitives.parse_uri(trimmed) {
                Ok(ref) if ref.app_id == "issue-board" and ref.kind == "board" => Ok(ref.id)
                _ => Err(InvalidBoardRef)
            }
        }
    }

    ## Emit newline-delimited ID-graph triples (`subject\tpredicate\tjson_value`)
    ## for an issue ref, including any `[[...]]` cross-links in its title.
    to_graph_record : IssueRef -> Str
    to_graph_record = |issue| {
        subject = if Primitives.trim_ascii(issue.uri) == "" { issue_uri(issue.key) } else { Primitives.trim_ascii(issue.uri) }
        base = [
            Primitives.graph_triple(subject, "type", Primitives.json_quote("issue")),
            Primitives.graph_triple(subject, "ref", Primitives.json_quote("issue:${issue.key}")),
            Primitives.graph_triple(subject, "title", Primitives.json_quote(issue.title)),
            Primitives.graph_triple(subject, "status", Primitives.json_quote(status_tag(issue.status))),
        ]
        board_lines =
            if Primitives.trim_ascii(issue.board_id) == "" {
                []
            } else {
                [Primitives.graph_triple(subject, "board", Primitives.json_quote(board_uri(issue.board_id)))]
            }
        link_lines = List.map(Primitives.extract_refs(issue.title), |tgt| {
            Primitives.graph_triple(subject, "links_to", Primitives.json_quote(tgt))
        })
        Str.join_with(List.concat(base, List.concat(board_lines, link_lines)), "\n")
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
        and IssueBoardApi.wikilink("ID-42") == "[[issue:ID-42]]"
}

expect {
    IssueBoardApi.parse_issue_ref("id.issue-board/v1:issue:ID-9") == Ok("ID-9")
        and IssueBoardApi.parse_issue_ref("id.jira/v1:issue:ID-10") == Ok("ID-10")
        and IssueBoardApi.parse_issue_ref("issue:ID-11") == Ok("ID-11")
        and IssueBoardApi.parse_issue_ref("note:nope") == Err(InvalidIssueRef)
        and IssueBoardApi.parse_board_ref("id.issue-board/v1:board:core") == Ok("core")
        and IssueBoardApi.parse_board_ref("id.jira/v1:board:legacy") == Ok("legacy")
        and IssueBoardApi.parse_board_ref("board:sprint-1") == Ok("sprint-1")
        and IssueBoardApi.parse_board_ref("board: ") == Err(InvalidBoardRef)
}

expect {
    issue = {
        key: "ID-42",
        title: "Add transclude engine [[note:spec]]",
        status: IssueBoardApi.Status.Doing,
        board_id: "core",
        uri: IssueBoardApi.issue_uri("ID-42"),
    }
    hint = IssueBoardApi.to_hint(issue, AutoHints.Source.Board)
    rec = IssueBoardApi.to_graph_record(issue)
    hint.ref == "issue:ID-42"
        and hint.detail == "doing"
        and (match IssueBoardApi.parse_status("IN-PROGRESS") { Ok(IssueBoardApi.Status.Doing) => Bool.True, _ => Bool.False })
        and Str.contains(rec, "id.issue-board/v1:issue:ID-42\ttype\t\"issue\"")
        and Str.contains(rec, "\tstatus\t\"doing\"")
        and Str.contains(rec, "\tboard\t\"id.issue-board/v1:board:core\"")
        and Str.contains(rec, "\tlinks_to\t\"note:spec\"")
}
