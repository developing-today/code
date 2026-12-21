//! Read classification for `fleet gh`: is an invocation read-only?
//! Split out of `gh.rs` for the production-line guard (#16255
//! slice 20). The parent module re-exports every item, so existing
//! paths (including the test modules' `super::` imports) are
//! unchanged. Only the shapes the fleet actually scripts are
//! whitelisted; anything unrecognized is a write.

/// Is this `gh` invocation read-only? Only the shapes the fleet
/// actually scripts are whitelisted; anything unrecognized is a
/// write (the safe default: writes repeat only on pre-execution
/// refusals). Oracle: `gh <verb> --help` — list/view/status verbs
/// mutate nothing; `api` mutates only when fields or an explicit
/// non-GET method make it POST-class.
pub(crate) fn is_read_call(args: &[String]) -> bool {
    let Some(verb) = args.first().map(|s| s.as_str()) else {
        return false;
    };
    match verb {
        // A clustered short option such as `-it VALUE` hides which
        // token is the endpoint and which is a value, so it is never
        // trusted as a read (#12157 review).
        "api" if args[1..].iter().any(|a| is_short_option_cluster(a)) => false,
        "api" if api_endpoint(&args[1..]) == Some("graphql") => is_graphql_read(&args[1..]),
        "api" => {
            // gh api: GET unless --method says otherwise or a field
            // flag (-f/-F/--field/--raw-field/--input) implies POST.
            let mut i = 1;
            while i < args.len() {
                let a = args[i].as_str();
                // `-fkey=value` / `-Fkey=value` are the same field
                // flags with the value attached.
                if a.starts_with("-f")
                    || a.starts_with("-F")
                    || a == "--field"
                    || a == "--raw-field"
                    || a == "--input"
                    || a.starts_with("--field=")
                    || a.starts_with("--raw-field=")
                    || a.starts_with("--input=")
                {
                    return false;
                }
                if a == "--method" || a == "-X" {
                    match args.get(i + 1).map(|s| s.as_str()) {
                        Some("GET") | Some("HEAD") => {}
                        _ => return false,
                    }
                    i += 1;
                } else if let Some(m) = a.strip_prefix("--method=").or(a.strip_prefix("-X")) {
                    if m != "GET" && m != "HEAD" {
                        return false;
                    }
                }
                i += 1;
            }
            true
        }
        "list" | "view" | "status" | "search" | "diff" | "checks" => true,
        "project" | "issue" | "pr" | "repo" | "label" | "release" | "run" | "workflow" | "gist"
        | "cache" | "ruleset" | "secret" | "variable" | "org" | "alias" | "config" => {
            matches!(
                args.get(1).map(|s| s.as_str()),
                Some("list" | "view" | "status" | "field-list" | "item-list" | "diff" | "checks")
            )
        }
        "auth" => matches!(args.get(1).map(|s| s.as_str()), Some("status" | "token")),
        _ => false,
    }
}

/// `gh api` flags that take the next argument as their value
/// (`gh api --help`), so that value is not mistaken for the endpoint.
pub(crate) const GH_API_VALUE_FLAGS: [&str; 17] = [
    "-f",
    "-F",
    "--field",
    "--raw-field",
    "--input",
    "-X",
    "--method",
    "-H",
    "--header",
    "-q",
    "--jq",
    "-t",
    "--template",
    "-p",
    "--preview",
    "--hostname",
    "--cache",
];

/// The endpoint argument of a `gh api` call (the first positional),
/// given the arguments after `api`.
/// Is `a` several short flags run together, like `-it`? gh api's
/// short options that take a value (`-f -F -H -X -p -q -t`) may carry
/// it attached (`-tTEMPLATE`), which is one option, not a cluster.
/// Any other short option longer than two characters starts with a
/// boolean flag (`-i`) followed by more flags.
pub(crate) fn is_short_option_cluster(a: &str) -> bool {
    let mut chars = a.chars();
    chars.next() == Some('-')
        && a.len() > 2
        && !a.starts_with("--")
        && !matches!(chars.next(), Some('f' | 'F' | 'H' | 'X' | 'p' | 'q' | 't'))
}

pub(crate) fn api_endpoint(args: &[String]) -> Option<&str> {
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if GH_API_VALUE_FLAGS.contains(&a) {
            i += 2;
            continue;
        }
        if !a.starts_with('-') {
            return Some(a);
        }
        i += 1;
    }
    None
}

/// Is this `gh api graphql` call a query rather than a mutation?
/// GraphQL always POSTs, so the field flags say nothing; the
/// operation does. Read-only only when the `query` field is given
/// inline and its operation is an anonymous `{ ... }` selection or a
/// named `query`. A query read from a file (`query=@path`) or stdin
/// (`--input`), or any operation that cannot be told apart, counts
/// as a write (#12154).
pub(crate) fn is_graphql_read(args: &[String]) -> bool {
    let mut query: Option<&str> = None;
    let mut queries = 0;
    let mut typed = false;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--input" || a.starts_with("--input=") {
            return false;
        }
        let is_field_flag = a == "-f" || a == "-F" || a == "--field" || a == "--raw-field";
        if !is_field_flag && GH_API_VALUE_FLAGS.contains(&a) {
            // Another option's value (a --template, --jq, header...) is
            // never a field, even when it looks like `-fquery=...`.
            i += 2;
            continue;
        }
        // `-F`/`--field` values are typed: gh fills `{owner}`, `{repo}`
        // and `{branch}` in them before sending.
        let is_typed = a == "-F"
            || a == "--field"
            || a.starts_with("--field=")
            || (a.starts_with("-F") && a.len() > 2);
        let field = if is_field_flag {
            i += 1;
            args.get(i).map(|s| s.as_str())
        } else {
            a.strip_prefix("--field=")
                .or(a.strip_prefix("--raw-field="))
                .or(a.strip_prefix("-f").filter(|v| !v.is_empty()))
                .or(a.strip_prefix("-F").filter(|v| !v.is_empty()))
        };
        if let Some(v) = field.and_then(|f| f.strip_prefix("query=")) {
            query = Some(v);
            typed = is_typed;
            queries += 1;
        }
        i += 1;
    }
    let Some(query) = query else {
        return false;
    };
    // Which of several query fields gh sends is not ours to guess.
    if queries > 1 {
        return false;
    }
    if query.starts_with('@') {
        return false;
    }
    // A typed field's placeholders are expanded by gh, so the text we
    // see is not the operation gh sends; `{repo}` could become
    // `mutation`. Treat any expandable placeholder as a write.
    if typed
        && ["{owner}", "{repo}", "{branch}"]
            .iter()
            .any(|p| query.contains(p))
    {
        return false;
    }
    // A document can hold several operations and `operationName` picks
    // one, so a mutation or subscription anywhere in it makes the call
    // a write. The word scan is coarse on purpose: a `mutation` inside
    // a string or comment only errs toward treating a read as a write.
    let has_write_operation = query
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .any(|word| word == "mutation" || word == "subscription");
    if has_write_operation {
        return false;
    }
    let mut rest = query.trim_start();
    // Skip leading `#` comments.
    while let Some(after) = rest.strip_prefix('#') {
        rest = after
            .split_once('\n')
            .map_or("", |(_, tail)| tail)
            .trim_start();
    }
    if rest.starts_with('{') {
        return true;
    }
    match rest.strip_prefix("query") {
        Some(tail) => !tail.starts_with(|c: char| c.is_alphanumeric() || c == '_'),
        None => false,
    }
}
