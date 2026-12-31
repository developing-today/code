//! Detect and validate stdin-supplied values for `gh secret set` and
//! `gh variable set` (#15556).

/// The index and word of the `gh` command in `args`, past any
/// inherited flags given before it (the scan `command_word` does,
/// keeping the position so the subcommand after it can be read).
fn command_word_at(args: &[String]) -> Option<(usize, &str)> {
    let mut i = 0;
    while let Some(a) = args.get(i) {
        let a = a.as_str();
        if a == "-R" || a == "--repo" {
            i += 2;
        } else if a.starts_with('-') {
            i += 1;
        } else {
            return Some((i, a));
        }
    }
    None
}

/// Is this a `secret set` / `variable set` call — the two commands
/// whose value can come from `--body`, an `--env-file`, or stdin
/// (`gh secret set --help`, `gh variable set --help`)?
pub(super) fn is_value_set(args: &[String]) -> bool {
    let Some((i, word)) = command_word_at(args) else {
        return false;
    };
    (word == "secret" || word == "variable") && args.get(i + 1).map(|s| s.as_str()) == Some("set")
}

/// The `--body` value of a value-set call, when a body flag is
/// present in any spelling (`--body V`, `--body=V`, `-b V`, `-bV`).
pub(super) fn body_value(args: &[String]) -> Option<Option<&str>> {
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--body" || a == "-b" {
            return Some(args.get(i + 1).map(|s| s.as_str()));
        }
        if let Some(v) = a.strip_prefix("--body=") {
            return Some(Some(v));
        }
        if a.starts_with("-b") && a.len() > 2 {
            return Some(Some(&a[2..]));
        }
        i += 1;
    }
    None
}

/// The `--env-file` target of a value-set call, when present in any
/// spelling (`--env-file F`, `--env-file=F`, `-f F`, `-fF`); `-`
/// means gh reads the file from stdin.
pub(super) fn env_file_value(args: &[String]) -> Option<&str> {
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--env-file" || a == "-f" {
            return args.get(i + 1).map(|s| s.as_str());
        }
        if let Some(v) = a.strip_prefix("--env-file=") {
            return Some(v);
        }
        if a.starts_with("-f") && a.len() > 2 {
            return Some(&a[2..]);
        }
        i += 1;
    }
    None
}

/// Does stdin supply this call's value? True for a value-set call
/// with no `--body` whose `--env-file` is absent or `-`: real gh
/// then reads the value from stdin (`gh secret set --help`: the
/// body flag "reads from standard input if not specified").
/// Oracle: those --help texts (#15556).
pub(super) fn stdin_supplies_value(args: &[String]) -> bool {
    is_value_set(args)
        && body_value(args).is_none()
        && matches!(env_file_value(args), None | Some("-"))
}

/// The loud refusal for a value-set call that would store an empty
/// value, or None when the call carries a non-empty value.
/// `piped_stdin` is the stdin bytes fleet buffered for replay, or
/// None when stdin is a terminal (gh prompts interactively; the
/// prompt is the caller's own choice and is not second-guessed).
/// An empty `--body` is refused regardless of stdin. Oracle:
/// #15556 — real gh stores an empty stdin read / empty body as an
/// empty secret and exits 0, so the failure is silent downstream.
pub(super) fn empty_value_error(args: &[String], piped_stdin: Option<&[u8]>) -> Option<String> {
    if !is_value_set(args) {
        return None;
    }
    if let Some(body) = body_value(args) {
        return match body {
            Some(v) if !v.is_empty() => None,
            _ => Some(
                "secret/variable set with an empty --body would store an empty value; \
                 refusing (pass a non-empty --body, or pipe the value on stdin)"
                    .to_string(),
            ),
        };
    }
    if !stdin_supplies_value(args) {
        return None;
    }
    match piped_stdin {
        Some(bytes) if bytes.iter().all(|b| b.is_ascii_whitespace()) => Some(
            "secret/variable set reads its value from stdin, but stdin is empty; \
             refusing to store an empty value (pipe the value, or pass --body)"
                .to_string(),
        ),
        _ => None,
    }
}
