import hash.Blake3

## Pure-Roc content transposition & dynamic `@ref` engine.
##
## Supports:
## - Parsing `@ref(target="...", k1="v1", ...)`, `[[target]]`, and `![[target]]`
##   with escaping (`\@ref(`, `\[[`, `\"`, `\\`) and malformed directive errors.
## - Canonical input manifests (`template_sha`, `date`, `version`, sorted named args)
##   hashed with BLAKE3 into `instantiation_sha`.
## - Explicit two-mode editing model:
##   - `Template`: preserves live `@ref(...)` directives; reopening on a new day
##     yields a new `instantiation_sha` containing that day's inputs.
##   - `Pinned`: materializes and pins every resolved ref's `target_sha` + args
##     into a frozen snapshot so reopening later always yields the exact shown
##     document and `instantiation_sha`.
## - Cycle detection (`max_depth` + visited target set).
Transclude := {}.{
    Arg := { key : Str, value : Str }.{}

    DirectiveKind := [AtRef, Wikilink, Embed].{}

    Directive := {
        kind : DirectiveKind,
        target : Str,
        args : List(Arg),
        raw : Str,
    }.{}

    ParseError := [
        UnclosedDirective(Str),
        MalformedArg(Str),
        MissingTarget(Str),
    ].{}

    EditMode := [Template, Pinned].{}

    ResolvedRef := {
        ref : Str,
        target_sha : Str,
        args : List(Arg),
        content : Str,
    }.{}

    Manifest := {
        template_sha : Str,
        date : Str,
        version : Str,
        resolved_refs : List(ResolvedRef),
        canonical_json : Str,
        instantiation_sha : Str,
    }.{}

    Snapshot := {
        mode : EditMode,
        source_body : Str,
        rendered_body : Str,
        manifest : Manifest,
    }.{}

    ResolveError := [
        CycleDetected(Str),
        MaxDepthExceeded(U64),
    ].{}

    LocalEntry : {
        ref_id : Str,
        content : Str,
        updated_date : Str,
    }

    ## Hash arbitrary UTF-8 content to a 64-char lowercase BLAKE3 hex digest.
    digest_str : Str -> Str
    digest_str = |text| Blake3.hash_str(text)

    ## Parse `@ref(...)`, `[[target]]`, and `![[target]]` directives from `body`.
    ## Escaped `\@ref(` and `\[[` sequences are treated as literal text.
    parse_directives : Str -> Try(List(Directive), ParseError)
    parse_directives = |body| {
        bytes = Str.to_utf8(body)
        parse_scan(bytes, 0, List.len(bytes), [])
    }

    ## Format a directive back into its canonical string representation.
    ## `@ref` arguments are emitted in canonical sorted order with `target` first.
    format_directive : Directive -> Str
    format_directive = |d| match d.kind {
        DirectiveKind.Wikilink => "[[${d.target}]]"
        DirectiveKind.Embed =>
            if List.is_empty(d.args) {
                "![[${d.target}]]"
            } else {
                embed_sorted = sort_args(List.drop_if(d.args, |a| a.key == "target"))
                embed_parts = List.map(embed_sorted, |a| "${a.key}=${a.value}")
                "![[${d.target}|${Str.join_with(embed_parts, "|")}]]"
            }
        DirectiveKind.AtRef => {
            target_part = "target=\"${escape_quoted(d.target)}\""
            sorted = sort_args(List.drop_if(d.args, |a| a.key == "target"))
            arg_parts = List.map(sorted, |a| "${a.key}=\"${escape_quoted(a.value)}\"")
            all_parts = List.concat([target_part], arg_parts)
            "@ref(${Str.join_with(all_parts, ", ")})"
        }
    }

    ## Canonical lexicographic sort of named arguments by `key`, then `value`.
    sort_args : List(Arg) -> List(Arg)
    sort_args = |args| List.fold(args, [], insert_arg_sorted)

    ## Rewrite unescaped `@ref(...)` directives in `template_body` into canonical
    ## sorted-argument form while preserving non-directive prose, `[[...]]`,
    ## `![[...]]`, and escaped directives verbatim. Falls back to the raw string
    ## if parsing fails.
    canonicalize_template_body : Str -> Str
    canonicalize_template_body = |template_body| {
        bytes = Str.to_utf8(template_body)
        match canonicalize_scan(bytes, 0, List.len(bytes), []) {
            Ok(out_bytes) => bytes_to_str(out_bytes)
            Err(_) => template_body
        }
    }

    ## Build a canonical input manifest and compute `instantiation_sha` via BLAKE3.
    build_manifest : Str, Str, Str, List(ResolvedRef) -> Manifest
    build_manifest = |template_body, date, version, resolved_refs| {
        template_sha = Blake3.hash_str(canonicalize_template_body(template_body))
        normalized_refs = List.map(resolved_refs, |r| {
            ..r,
            args: sort_args(r.args),
        })
        canonical_refs = List.fold(normalized_refs, [], insert_ref_sorted)
        refs_json = List.map(canonical_refs, ref_to_canonical_json)
        canonical_json = "{\"template_sha\":\"${escape_json(template_sha)}\",\"date\":\"${escape_json(date)}\",\"version\":\"${escape_json(version)}\",\"resolved_refs\":[${Str.join_with(refs_json, ",")}]}"
        instantiation_sha = Blake3.hash_str(canonical_json)
        {
            template_sha,
            date,
            version,
            resolved_refs: canonical_refs,
            canonical_json,
            instantiation_sha,
        }
    }

    ## Instantiate a document template in `Template` mode for a given `date`, `version`,
    ## and resolved references.
    instantiate : Str, Str, Str, List(ResolvedRef) -> Snapshot
    instantiate = |source_body, date, version, resolved_refs| {
        manifest = build_manifest(source_body, date, version, resolved_refs)
        rendered_body = render_body(source_body, resolved_refs)
        {
            mode: EditMode.Template,
            source_body,
            rendered_body,
            manifest,
        }
    }

    ## Edit the root template body while preserving live `@ref(...)` directives.
    ## Switches mode back to `Template` and recomputes `template_sha` + `instantiation_sha`.
    edit_template : Snapshot, Str -> Snapshot
    edit_template = |snapshot, new_source_body| {
        manifest = build_manifest(
            new_source_body,
            snapshot.manifest.date,
            snapshot.manifest.version,
            snapshot.manifest.resolved_refs,
        )
        rendered_body = render_body(new_source_body, snapshot.manifest.resolved_refs)
        {
            mode: EditMode.Template,
            source_body: new_source_body,
            rendered_body,
            manifest,
        }
    }

    ## Pin a snapshot so every resolved ref's `target_sha` and sorted args are
    ## frozen inside `source_body` and `mode` becomes `Pinned`.
    ## Reopening a pinned snapshot always yields the exact shown document and SHA.
    pin_snapshot : Snapshot -> Snapshot
    pin_snapshot = |snapshot| {
        pinned_source = pin_directives_in_body(snapshot.source_body, snapshot.manifest.resolved_refs)
        {
            mode: EditMode.Pinned,
            source_body: pinned_source,
            rendered_body: snapshot.rendered_body,
            manifest: snapshot.manifest,
        }
    }

    ## Reopen a snapshot on a potentially new `date` with updated live references.
    ## - `Pinned`: returns the exact frozen snapshot unchanged (invariant SHA & body).
    ## - `Template`: re-instantiates with the new date and live references (new SHA).
    reopen : Snapshot, Str, List(ResolvedRef) -> Snapshot
    reopen = |snapshot, new_date, live_refs| match snapshot.mode {
        EditMode.Pinned => snapshot
        EditMode.Template => instantiate(snapshot.source_body, new_date, snapshot.manifest.version, live_refs)
    }

    ## Check whether expanding `target` violates `visited` (cycle) or `max_depth`.
    check_cycle : Str, List(Str), U64, U64 -> Try({}, ResolveError)
    check_cycle = |target, visited, depth, max_depth| {
        if depth > max_depth {
            Err(ResolveError.MaxDepthExceeded(max_depth))
        } else if List.any(visited, |v| v == target) {
            Err(ResolveError.CycleDetected(target))
        } else {
            Ok({})
        }
    }

    ## Build deterministic `List(ResolvedRef)` from local app entries
    ## (`{ ref_id, content, updated_date }`) so Roc apps can pass real resolved
    ## references into `instantiate` / `reopen` / `pin_snapshot` instead of `[]`.
    ## Skips entries with empty `ref_id`. Computes `target_sha` via BLAKE3 over
    ## `updated_date` + `content` and attaches `date` arg when `updated_date` is non-empty.
    resolve_local_entries : List(LocalEntry) -> List(ResolvedRef)
    resolve_local_entries = |entries| {
        List.fold(entries, [], |acc, entry| {
            clean_id = trim_ascii(entry.ref_id)
            if clean_id == "" {
                acc
            } else {
                clean_date = trim_ascii(entry.updated_date)
                hash_input =
                    if clean_date == "" {
                        entry.content
                    } else {
                        "${clean_date}\n${entry.content}"
                    }
                args =
                    if clean_date == "" {
                        []
                    } else {
                        [{ key: "date", value: clean_date }]
                    }
                resolved = {
                    ref: clean_id,
                    target_sha: Blake3.hash_str(hash_input),
                    args,
                    content: entry.content,
                }
                List.append(acc, resolved)
            }
        })
    }

    ## Filter `resolve_local_entries(entries)` to only entries referenced by
    ## `@ref(...)` or `![[...]]` directives in `body`.
    resolve_for_body : Str, List(LocalEntry) -> List(ResolvedRef)
    resolve_for_body = |body, entries| match parse_directives(body) {
        Err(_) => resolve_local_entries(entries)
        Ok(dirs) => {
            wanted_targets = List.fold(dirs, [], |acc, dir| match dir.kind {
                DirectiveKind.Wikilink => acc
                DirectiveKind.AtRef => List.append(acc, dir.target)
                DirectiveKind.Embed => List.append(acc, dir.target)
            })
            matching = List.keep_if(entries, |entry| {
                cid = trim_ascii(entry.ref_id)
                cid != "" and List.any(wanted_targets, |wt| wt == cid)
            })
            resolve_local_entries(matching)
        }
    }
}

# --- Parsing helpers ---

parse_scan : List(U8), U64, U64, List(Transclude.Directive) -> Try(List(Transclude.Directive), Transclude.ParseError)
parse_scan = |bytes, i, len, acc| {
    if i >= len {
        Ok(acc)
    } else if starts_with_bytes(bytes, i, [64, 114, 101, 102, 40]) {
        # "@ref("
        if is_escaped_at(bytes, i) {
            parse_scan(bytes, i + 5, len, acc)
        } else {
            match find_at_ref_close(bytes, i + 5, len, Bool.False) {
                Err(_) => Err(Transclude.ParseError.UnclosedDirective(slice_str(bytes, i, len - i)))
                Ok(close_idx) => {
                    raw = slice_str(bytes, i, close_idx + 1 - i)
                    inner = slice_str(bytes, i + 5, close_idx - (i + 5))
                    match parse_at_ref_args(inner, raw) {
                        Err(err) => Err(err)
                        Ok(dir) => parse_scan(bytes, close_idx + 1, len, List.append(acc, dir))
                    }
                }
            }
        }
    } else if starts_with_bytes(bytes, i, [33, 91, 91]) {
        # "![["
        if is_escaped_at(bytes, i) {
            parse_scan(bytes, i + 3, len, acc)
        } else {
            match find_close_brackets(bytes, i + 3, len) {
                Err(_) => Err(Transclude.ParseError.UnclosedDirective(slice_str(bytes, i, len - i)))
                Ok(close_idx) => {
                    raw = slice_str(bytes, i, close_idx + 2 - i)
                    inner = slice_str(bytes, i + 3, close_idx - (i + 3))
                    match parse_embed_inner(inner, raw) {
                        Err(err) => Err(err)
                        Ok(dir) => parse_scan(bytes, close_idx + 2, len, List.append(acc, dir))
                    }
                }
            }
        }
    } else if starts_with_bytes(bytes, i, [91, 91]) {
        # "[["
        if is_escaped_at(bytes, i) {
            parse_scan(bytes, i + 2, len, acc)
        } else {
            match find_close_brackets(bytes, i + 2, len) {
                Err(_) => Err(Transclude.ParseError.UnclosedDirective(slice_str(bytes, i, len - i)))
                Ok(close_idx) => {
                    raw = slice_str(bytes, i, close_idx + 2 - i)
                    target = trim_ascii(slice_str(bytes, i + 2, close_idx - (i + 2)))
                    if target == "" {
                        Err(Transclude.ParseError.MissingTarget(raw))
                    } else {
                        dir = { kind: Transclude.DirectiveKind.Wikilink, target, args: [], raw }
                        parse_scan(bytes, close_idx + 2, len, List.append(acc, dir))
                    }
                }
            }
        }
    } else {
        parse_scan(bytes, i + 1, len, acc)
    }
}

find_at_ref_close : List(U8), U64, U64, Bool -> Try(U64, [NotFound])
find_at_ref_close = |bytes, i, len, in_quote| {
    if i >= len {
        Err(NotFound)
    } else {
        b = byte_at(bytes, i)
        if in_quote {
            if b == 92 and i + 1 < len {
                find_at_ref_close(bytes, i + 2, len, Bool.True)
            } else if b == 34 {
                find_at_ref_close(bytes, i + 1, len, Bool.False)
            } else {
                find_at_ref_close(bytes, i + 1, len, Bool.True)
            }
        } else if b == 34 {
            find_at_ref_close(bytes, i + 1, len, Bool.True)
        } else if b == 41 {
            Ok(i)
        } else if b == 10 or b == 13 {
            Err(NotFound)
        } else {
            find_at_ref_close(bytes, i + 1, len, Bool.False)
        }
    }
}

parse_at_ref_args : Str, Str -> Try(Transclude.Directive, Transclude.ParseError)
parse_at_ref_args = |inner, raw| {
    parts = split_args_csv(Str.to_utf8(inner), 0, List.len(Str.to_utf8(inner)), 0, Bool.False, [])
    parsed = parse_arg_list(parts, [])
    match parsed {
        Err(err) => Err(err)
        Ok(args) => {
            match find_arg_value(args, "target") {
                Err(_) => Err(Transclude.ParseError.MissingTarget(raw))
                Ok(target) => {
                    if target == "" {
                        Err(Transclude.ParseError.MissingTarget(raw))
                    } else {
                        other_args = List.drop_if(args, |a| a.key == "target")
                        Ok({
                            kind: Transclude.DirectiveKind.AtRef,
                            target,
                            args: Transclude.sort_args(other_args),
                            raw,
                        })
                    }
                }
            }
        }
    }
}

split_args_csv : List(U8), U64, U64, U64, Bool, List(Str) -> List(Str)
split_args_csv = |bytes, i, len, start, in_quote, acc| {
    if i >= len {
        part = trim_ascii(slice_str(bytes, start, len - start))
        if part == "" { acc } else { List.append(acc, part) }
    } else {
        b = byte_at(bytes, i)
        if in_quote {
            if b == 92 and i + 1 < len {
                split_args_csv(bytes, i + 2, len, start, Bool.True, acc)
            } else if b == 34 {
                split_args_csv(bytes, i + 1, len, start, Bool.False, acc)
            } else {
                split_args_csv(bytes, i + 1, len, start, Bool.True, acc)
            }
        } else if b == 34 {
            split_args_csv(bytes, i + 1, len, start, Bool.True, acc)
        } else if b == 44 {
            part = trim_ascii(slice_str(bytes, start, i - start))
            next_acc = if part == "" { acc } else { List.append(acc, part) }
            split_args_csv(bytes, i + 1, len, i + 1, Bool.False, next_acc)
        } else {
            split_args_csv(bytes, i + 1, len, start, Bool.False, acc)
        }
    }
}

parse_arg_list : List(Str), List(Transclude.Arg) -> Try(List(Transclude.Arg), Transclude.ParseError)
parse_arg_list = |parts, acc| match parts {
    [] => Ok(acc)
    [first, .. as rest] => match Str.split_first(first, "=") {
        Err(_) => Err(Transclude.ParseError.MalformedArg(first))
        Ok({ before: k_raw, after: v_raw }) => {
            key = trim_ascii(k_raw)
            val_trimmed = trim_ascii(v_raw)
            if key == "" or !is_valid_key(key) {
                Err(Transclude.ParseError.MalformedArg(first))
            } else {
                match parse_arg_value(val_trimmed) {
                    Err(_) => Err(Transclude.ParseError.MalformedArg(first))
                    Ok(value) => parse_arg_list(rest, List.append(acc, { key, value }))
                }
            }
        }
    }
}

is_valid_key : Str -> Bool
is_valid_key = |key| {
    bytes = Str.to_utf8(key)
    !List.is_empty(bytes)
        and List.all(bytes, |b| {
            (b >= 97 and b <= 122)
                or (b >= 65 and b <= 90)
                or (b >= 48 and b <= 57)
                or b == 95
                or b == 45
        })
}

parse_arg_value : Str -> Try(Str, [BadValue])
parse_arg_value = |raw| {
    bytes = Str.to_utf8(raw)
    len = List.len(bytes)
    if len >= 2 and byte_at(bytes, 0) == 34 and byte_at(bytes, len - 1) == 34 {
        unescape_quoted(bytes, 1, len - 1, [])
    } else if len == 0 {
        Err(BadValue)
    } else {
        Ok(raw)
    }
}

unescape_quoted : List(U8), U64, U64, List(U8) -> Try(Str, [BadValue])
unescape_quoted = |bytes, i, end, acc| {
    if i >= end {
        Ok(bytes_to_str(acc))
    } else {
        b = byte_at(bytes, i)
        if b == 92 and i + 1 < end {
            next = byte_at(bytes, i + 1)
            unesc = match next {
                34 => 34
                92 => 92
                110 => 10
                114 => 13
                116 => 9
                other => other
            }
            unescape_quoted(bytes, i + 2, end, List.append(acc, unesc))
        } else if b == 34 {
            Err(BadValue)
        } else {
            unescape_quoted(bytes, i + 1, end, List.append(acc, b))
        }
    }
}

find_arg_value : List(Transclude.Arg), Str -> Try(Str, [NotFound])
find_arg_value = |args, key| match args {
    [] => Err(NotFound)
    [first, .. as rest] => if first.key == key { Ok(first.value) } else { find_arg_value(rest, key) }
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

canonicalize_scan : List(U8), U64, U64, List(U8) -> Try(List(U8), [Fallback])
canonicalize_scan = |bytes, i, len, acc| {
    if i >= len {
        Ok(acc)
    } else if starts_with_bytes(bytes, i, [64, 114, 101, 102, 40]) {
        # "@ref("
        if is_escaped_at(bytes, i) {
            canonicalize_scan(bytes, i + 5, len, List.concat(acc, List.sublist(bytes, { start: i, len: 5 })))
        } else {
            match find_at_ref_close(bytes, i + 5, len, Bool.False) {
                Err(_) => Err(Fallback)
                Ok(close_idx) => {
                    raw = slice_str(bytes, i, close_idx + 1 - i)
                    inner = slice_str(bytes, i + 5, close_idx - (i + 5))
                    match parse_at_ref_args(inner, raw) {
                        Err(_) => Err(Fallback)
                        Ok(dir) => {
                            formatted_bytes = Str.to_utf8(Transclude.format_directive(dir))
                            canonicalize_scan(bytes, close_idx + 1, len, List.concat(acc, formatted_bytes))
                        }
                    }
                }
            }
        }
    } else if starts_with_bytes(bytes, i, [33, 91, 91]) {
        # "![["
        if is_escaped_at(bytes, i) {
            canonicalize_scan(bytes, i + 3, len, List.concat(acc, List.sublist(bytes, { start: i, len: 3 })))
        } else {
            match find_close_brackets(bytes, i + 3, len) {
                Err(_) => Err(Fallback)
                Ok(close_idx) => {
                    span_len = close_idx + 2 - i
                    canonicalize_scan(bytes, close_idx + 2, len, List.concat(acc, List.sublist(bytes, { start: i, len: span_len })))
                }
            }
        }
    } else if starts_with_bytes(bytes, i, [91, 91]) {
        # "[["
        if is_escaped_at(bytes, i) {
            canonicalize_scan(bytes, i + 2, len, List.concat(acc, List.sublist(bytes, { start: i, len: 2 })))
        } else {
            match find_close_brackets(bytes, i + 2, len) {
                Err(_) => Err(Fallback)
                Ok(close_idx) => {
                    span_len = close_idx + 2 - i
                    canonicalize_scan(bytes, close_idx + 2, len, List.concat(acc, List.sublist(bytes, { start: i, len: span_len })))
                }
            }
        }
    } else {
        canonicalize_scan(bytes, i + 1, len, List.append(acc, byte_at(bytes, i)))
    }
}

# --- Rendering & pinning helpers ---

render_body : Str, List(Transclude.ResolvedRef) -> Str
render_body = |source_body, refs|
    rewrite_directives_in_body(source_body, |d| match d.kind {
        Transclude.DirectiveKind.Wikilink => d.raw
        Transclude.DirectiveKind.AtRef => match find_resolved(refs, d.target, d.args) {
            Ok(r) => r.content
            Err(_) => d.raw
        }
        Transclude.DirectiveKind.Embed => match find_resolved(refs, d.target, d.args) {
            Ok(r) => r.content
            Err(_) => d.raw
        }
    })

pin_directives_in_body : Str, List(Transclude.ResolvedRef) -> Str
pin_directives_in_body = |source_body, refs|
    rewrite_directives_in_body(source_body, |d| match d.kind {
        Transclude.DirectiveKind.Wikilink => d.raw
        Transclude.DirectiveKind.AtRef => match find_resolved(refs, d.target, d.args) {
            Ok(r) => {
                base_args = List.drop_if(d.args, |a| a.key == "sha")
                pinned_args = List.append(base_args, { key: "sha", value: r.target_sha })
                pinned_dir = {
                    kind: Transclude.DirectiveKind.AtRef,
                    target: d.target,
                    args: pinned_args,
                    raw: d.raw,
                }
                Transclude.format_directive(pinned_dir)
            }
            Err(_) => d.raw
        }
        Transclude.DirectiveKind.Embed => match find_resolved(refs, d.target, d.args) {
            Ok(r) => {
                r_base = List.drop_if(r.args, |a| a.key == "sha")
                d_base = List.drop_if(d.args, |a| a.key == "sha")
                merged_args = merge_embed_args(d_base, r_base)
                pinned_dir = {
                    kind: Transclude.DirectiveKind.AtRef,
                    target: d.target,
                    args: List.append(merged_args, { key: "sha", value: r.target_sha }),
                    raw: d.raw,
                }
                Transclude.format_directive(pinned_dir)
            }
            Err(_) => d.raw
        }
    })

rewrite_directives_in_body : Str, (Transclude.Directive -> Str) -> Str
rewrite_directives_in_body = |source_body, replace_dir| {
    bytes = Str.to_utf8(source_body)
    len = List.len(bytes)
    match rewrite_scan(bytes, 0, len, [], replace_dir) {
        Ok(out_bytes) => bytes_to_str(out_bytes)
        Err(_) => source_body
    }
}

rewrite_scan : List(U8), U64, U64, List(U8), (Transclude.Directive -> Str) -> Try(List(U8), [Fallback])
rewrite_scan = |bytes, i, len, acc, replace_dir| {
    if i >= len {
        Ok(acc)
    } else if starts_with_bytes(bytes, i, [64, 114, 101, 102, 40]) {
        # "@ref("
        if is_escaped_at(bytes, i) {
            rewrite_scan(bytes, i + 5, len, List.concat(acc, List.sublist(bytes, { start: i, len: 5 })), replace_dir)
        } else {
            match find_at_ref_close(bytes, i + 5, len, Bool.False) {
                Err(_) => Err(Fallback)
                Ok(close_idx) => {
                    raw = slice_str(bytes, i, close_idx + 1 - i)
                    inner = slice_str(bytes, i + 5, close_idx - (i + 5))
                    match parse_at_ref_args(inner, raw) {
                        Err(_) => Err(Fallback)
                        Ok(dir) => {
                            replacement_bytes = Str.to_utf8(replace_dir(dir))
                            rewrite_scan(bytes, close_idx + 1, len, List.concat(acc, replacement_bytes), replace_dir)
                        }
                    }
                }
            }
        }
    } else if starts_with_bytes(bytes, i, [33, 91, 91]) {
        # "![["
        if is_escaped_at(bytes, i) {
            rewrite_scan(bytes, i + 3, len, List.concat(acc, List.sublist(bytes, { start: i, len: 3 })), replace_dir)
        } else {
            match find_close_brackets(bytes, i + 3, len) {
                Err(_) => Err(Fallback)
                Ok(close_idx) => {
                    raw = slice_str(bytes, i, close_idx + 2 - i)
                    inner = slice_str(bytes, i + 3, close_idx - (i + 3))
                    match parse_embed_inner(inner, raw) {
                        Err(_) => Err(Fallback)
                        Ok(dir) => {
                            replacement_bytes = Str.to_utf8(replace_dir(dir))
                            rewrite_scan(bytes, close_idx + 2, len, List.concat(acc, replacement_bytes), replace_dir)
                        }
                    }
                }
            }
        }
    } else if starts_with_bytes(bytes, i, [91, 91]) {
        # "[["
        if is_escaped_at(bytes, i) {
            rewrite_scan(bytes, i + 2, len, List.concat(acc, List.sublist(bytes, { start: i, len: 2 })), replace_dir)
        } else {
            match find_close_brackets(bytes, i + 2, len) {
                Err(_) => Err(Fallback)
                Ok(close_idx) => {
                    target = trim_ascii(slice_str(bytes, i + 2, close_idx - (i + 2)))
                    if target == "" {
                        Err(Fallback)
                    } else {
                        span_len = close_idx + 2 - i
                        rewrite_scan(bytes, close_idx + 2, len, List.concat(acc, List.sublist(bytes, { start: i, len: span_len })), replace_dir)
                    }
                }
            }
        }
    } else {
        rewrite_scan(bytes, i + 1, len, List.append(acc, byte_at(bytes, i)), replace_dir)
    }
}

is_escaped_at : List(U8), U64 -> Bool
is_escaped_at = |bytes, idx| count_preceding_backslashes(bytes, idx, 0) % 2 == 1

count_preceding_backslashes : List(U8), U64, U64 -> U64
count_preceding_backslashes = |bytes, idx, acc| {
    if idx == 0 {
        acc
    } else if byte_at(bytes, idx - 1) == 92 {
        count_preceding_backslashes(bytes, idx - 1, acc + 1)
    } else {
        acc
    }
}

parse_embed_inner : Str, Str -> Try(Transclude.Directive, Transclude.ParseError)
parse_embed_inner = |inner, raw| {
    segments = Str.split_on(inner, "|")
    match segments {
        [] => Err(Transclude.ParseError.MissingTarget(raw))
        [first_seg, .. as rest_segs] => {
            target = trim_ascii(first_seg)
            if target == "" {
                Err(Transclude.ParseError.MissingTarget(raw))
            } else {
                parsed_args = List.fold(rest_segs, [], |acc_args, seg| {
                    clean_seg = trim_ascii(seg)
                    if clean_seg == "" {
                        acc_args
                    } else {
                        match Str.split_first(clean_seg, "=") {
                            Ok({ before: k_raw, after: v_raw }) => {
                                key = trim_ascii(k_raw)
                                val_raw = trim_ascii(v_raw)
                                if key == "" or !is_valid_key(key) or val_raw == "" {
                                    acc_args
                                } else {
                                    val_clean = match parse_arg_value(val_raw) {
                                        Ok(parsed_v) => parsed_v
                                        Err(_) => val_raw
                                    }
                                    List.append(acc_args, { key, value: val_clean })
                                }
                            }
                            Err(_) => List.append(acc_args, { key: "alias", value: clean_seg })
                        }
                    }
                })
                Ok({
                    kind: Transclude.DirectiveKind.Embed,
                    target,
                    args: Transclude.sort_args(parsed_args),
                    raw,
                })
            }
        }
    }
}

merge_embed_args : List(Transclude.Arg), List(Transclude.Arg) -> List(Transclude.Arg)
merge_embed_args = |dir_args, ref_args| {
    only_in_dir = List.drop_if(dir_args, |da| List.any(ref_args, |ra| ra.key == da.key))
    List.concat(only_in_dir, ref_args)
}

strip_sha_args : List(Transclude.Arg) -> List(Transclude.Arg)
strip_sha_args = |args| List.drop_if(args, |a| a.key == "sha")

find_resolved : List(Transclude.ResolvedRef), Str, List(Transclude.Arg) -> Try(Transclude.ResolvedRef, [NotFound])
find_resolved = |refs, target, args| {
    match find_resolved_exact(refs, target, args) {
        Ok(found) => Ok(found)
        Err(_) => find_resolved_by_ref(refs, target)
    }
}

find_resolved_exact : List(Transclude.ResolvedRef), Str, List(Transclude.Arg) -> Try(Transclude.ResolvedRef, [NotFound])
find_resolved_exact = |refs, target, args| {
    target_key = canonical_args_key(strip_sha_args(args))
    find_resolved_exact_key(refs, target, target_key)
}

find_resolved_exact_key : List(Transclude.ResolvedRef), Str, Str -> Try(Transclude.ResolvedRef, [NotFound])
find_resolved_exact_key = |refs, target, args_key| match refs {
    [] => Err(NotFound)
    [first, .. as rest] =>
        if first.ref == target and canonical_args_key(strip_sha_args(first.args)) == args_key {
            Ok(first)
        } else {
            find_resolved_exact_key(rest, target, args_key)
        }
}

find_resolved_by_ref : List(Transclude.ResolvedRef), Str -> Try(Transclude.ResolvedRef, [NotFound])
find_resolved_by_ref = |refs, target| match refs {
    [] => Err(NotFound)
    [first, .. as rest] => if first.ref == target { Ok(first) } else { find_resolved_by_ref(rest, target) }
}

# --- Canonical sorting & JSON encoding ---

insert_arg_sorted : List(Transclude.Arg), Transclude.Arg -> List(Transclude.Arg)
insert_arg_sorted = |sorted, item| match sorted {
    [] => [item]
    [head, .. as tail] => {
        if arg_lte(item, head) {
            List.concat([item, head], tail)
        } else {
            List.concat([head], insert_arg_sorted(tail, item))
        }
    }
}

arg_lte : Transclude.Arg, Transclude.Arg -> Bool
arg_lte = |a, b| {
    key_cmp = compare_str_bytes(Str.to_utf8(a.key), Str.to_utf8(b.key), 0)
    if key_cmp < 0 {
        Bool.True
    } else if key_cmp > 0 {
        Bool.False
    } else {
        compare_str_bytes(Str.to_utf8(a.value), Str.to_utf8(b.value), 0) <= 0
    }
}

insert_ref_sorted : List(Transclude.ResolvedRef), Transclude.ResolvedRef -> List(Transclude.ResolvedRef)
insert_ref_sorted = |sorted, item| match sorted {
    [] => [item]
    [head, .. as tail] => {
        if ref_lte(item, head) {
            List.concat([item, head], tail)
        } else {
            List.concat([head], insert_ref_sorted(tail, item))
        }
    }
}

ref_lte : Transclude.ResolvedRef, Transclude.ResolvedRef -> Bool
ref_lte = |a, b| {
    ref_cmp = compare_str_bytes(Str.to_utf8(a.ref), Str.to_utf8(b.ref), 0)
    if ref_cmp < 0 {
        Bool.True
    } else if ref_cmp > 0 {
        Bool.False
    } else {
        args_cmp = compare_str_bytes(
            Str.to_utf8(canonical_args_key(a.args)),
            Str.to_utf8(canonical_args_key(b.args)),
            0,
        )
        if args_cmp < 0 {
            Bool.True
        } else if args_cmp > 0 {
            Bool.False
        } else {
            compare_str_bytes(Str.to_utf8(a.target_sha), Str.to_utf8(b.target_sha), 0) <= 0
        }
    }
}

canonical_args_key : List(Transclude.Arg) -> Str
canonical_args_key = |args| {
    sorted = Transclude.sort_args(args)
    args_json = List.map(sorted, |a| "{\"k\":\"${escape_json(a.key)}\",\"v\":\"${escape_json(a.value)}\"}")
    Str.join_with(args_json, ",")
}

compare_str_bytes : List(U8), List(U8), U64 -> I64
compare_str_bytes = |a, b, i| {
    la = List.len(a)
    lb = List.len(b)
    if i >= la and i >= lb {
        0
    } else if i >= la {
        -1
    } else if i >= lb {
        1
    } else {
        ba = byte_at(a, i)
        bb = byte_at(b, i)
        if ba < bb {
            -1
        } else if ba > bb {
            1
        } else {
            compare_str_bytes(a, b, i + 1)
        }
    }
}

ref_to_canonical_json : Transclude.ResolvedRef -> Str
ref_to_canonical_json = |r| {
    args_json = canonical_args_key(r.args)
    "{\"ref\":\"${escape_json(r.ref)}\",\"target_sha\":\"${escape_json(r.target_sha)}\",\"args\":[${args_json}]}"
}

escape_quoted : Str -> Str
escape_quoted = |s| {
    s
        |> Str.replace_each("\\", "\\\\")
        |> Str.replace_each("\"", "\\\"")
        |> Str.replace_each("\n", "\\n")
        |> Str.replace_each("\r", "\\r")
        |> Str.replace_each("\t", "\\t")
}

escape_json : Str -> Str
escape_json = escape_quoted

# --- Low-level byte helpers ---

starts_with_bytes : List(U8), U64, List(U8) -> Bool
starts_with_bytes = |bytes, i, prefix| {
    plen = List.len(prefix)
    if i + plen > List.len(bytes) {
        Bool.False
    } else {
        bytes_match(bytes, i, prefix, 0, plen)
    }
}

bytes_match : List(U8), U64, List(U8), U64, U64 -> Bool
bytes_match = |bytes, i, prefix, j, plen| {
    if j >= plen {
        Bool.True
    } else if byte_at(bytes, i + j) != byte_at(prefix, j) {
        Bool.False
    } else {
        bytes_match(bytes, i, prefix, j + 1, plen)
    }
}

trim_ascii : Str -> Str
trim_ascii = |text| {
    bytes = Str.to_utf8(text)
    start = skip_ws_left(bytes, 0, List.len(bytes))
    end = skip_ws_right(bytes, List.len(bytes))
    if end <= start { "" } else { slice_str(bytes, start, end - start) }
}

skip_ws_left : List(U8), U64, U64 -> U64
skip_ws_left = |bytes, i, len| {
    if i >= len {
        len
    } else if is_ascii_ws(byte_at(bytes, i)) {
        skip_ws_left(bytes, i + 1, len)
    } else {
        i
    }
}

skip_ws_right : List(U8), U64 -> U64
skip_ws_right = |bytes, end| {
    if end == 0 {
        0
    } else if is_ascii_ws(byte_at(bytes, end - 1)) {
        skip_ws_right(bytes, end - 1)
    } else {
        end
    }
}

is_ascii_ws : U8 -> Bool
is_ascii_ws = |b| b == 32 or b == 9 or b == 10 or b == 13

slice_str : List(U8), U64, U64 -> Str
slice_str = |bytes, start, len| bytes_to_str(List.sublist(bytes, { start, len }))

byte_at : List(U8), U64 -> U8
byte_at = |bytes, idx| match List.get(bytes, idx) {
    Ok(b) => b
    Err(_) => 0
}

bytes_to_str : List(U8) -> Str
bytes_to_str = |bytes| match Str.from_utf8(bytes) {
    Ok(s) => s
    Err(_) => ""
}

# --- Unit tests ---

expect {
    body = "Quote: @ref(target=\"id.qotd/v1:daily:quote\", date=\"2026-12-31\", mode=\"short\") See [[issue:ID-7]] and ![[note:arch]]"
    match Transclude.parse_directives(body) {
        Ok(dirs) =>
            List.len(dirs) == 3
                and (match List.get(dirs, 0) {
                    Ok(d) =>
                        (match d.kind { Transclude.DirectiveKind.AtRef => Bool.True, _ => Bool.False })
                            and d.target == "id.qotd/v1:daily:quote"
                            and Transclude.format_directive(d) == "@ref(target=\"id.qotd/v1:daily:quote\", date=\"2026-12-31\", mode=\"short\")"
                    Err(_) => Bool.False
                })
                and (match List.get(dirs, 1) {
                    Ok(d) => (match d.kind { Transclude.DirectiveKind.Wikilink => Bool.True, _ => Bool.False }) and d.target == "issue:ID-7"
                    Err(_) => Bool.False
                })
                and (match List.get(dirs, 2) {
                    Ok(d) => (match d.kind { Transclude.DirectiveKind.Embed => Bool.True, _ => Bool.False }) and d.target == "note:arch"
                    Err(_) => Bool.False
                })
        Err(_) => Bool.False
    }
}

expect {
    # Escaped directives and escaped quotes inside values.
    body = "Literal \\@ref(target=\"x\") and \\[[y]] plus @ref(target=\"note:a\", label=\"hi \\\"world\\\"\")"
    match Transclude.parse_directives(body) {
        Ok(dirs) =>
            List.len(dirs) == 1
                and (match List.get(dirs, 0) {
                    Ok(d) =>
                        d.target == "note:a"
                            and Transclude.format_directive(d) == "@ref(target=\"note:a\", label=\"hi \\\"world\\\"\")"
                    Err(_) => Bool.False
                })
        Err(_) => Bool.False
    }
}

expect {
    # Malformed directive errors.
    unclosed = match Transclude.parse_directives("@ref(target=\"abc\"") {
        Err(Transclude.ParseError.UnclosedDirective(_)) => Bool.True
        _ => Bool.False
    }
    missing = match Transclude.parse_directives("@ref(date=\"2026-12-31\")") {
        Err(Transclude.ParseError.MissingTarget(_)) => Bool.True
        _ => Bool.False
    }
    bad_arg = match Transclude.parse_directives("@ref(not_a_pair)") {
        Err(Transclude.ParseError.MalformedArg(_)) => Bool.True
        _ => Bool.False
    }
    unclosed and missing and bad_arg
}

expect {
    # Daily rollover changes instantiation_sha when date or target_sha changes.
    tpl = "Today:\n@ref(target=\"id.qotd/v1:daily:quote\")"
    day1_refs = [
        { ref: "id.qotd/v1:daily:quote", target_sha: Transclude.digest_str("quote-day-1"), args: [{ key: "date", value: "2026-12-31" }], content: "Quote A" },
    ]
    day2_refs = [
        { ref: "id.qotd/v1:daily:quote", target_sha: Transclude.digest_str("quote-day-2"), args: [{ key: "date", value: "2027-01-01" }], content: "Quote B" },
    ]
    snap1 = Transclude.instantiate(tpl, "2026-12-31", "v1", day1_refs)
    snap2 = Transclude.reopen(snap1, "2027-01-01", day2_refs)
    snap1.rendered_body == "Today:\nQuote A"
        and snap2.rendered_body == "Today:\nQuote B"
        and snap1.manifest.instantiation_sha != snap2.manifest.instantiation_sha
        and snap1.manifest.template_sha == snap2.manifest.template_sha
}

expect {
    # Pinned snapshot SHA and rendered body stay invariant when source updates.
    tpl = "Banner: @ref(target=\"id.qotd/v1:daily:quote\")"
    day1_refs = [
        { ref: "id.qotd/v1:daily:quote", target_sha: Transclude.digest_str("quote-1"), args: [{ key: "date", value: "2026-12-31" }], content: "Original" },
    ]
    day2_refs = [
        { ref: "id.qotd/v1:daily:quote", target_sha: Transclude.digest_str("quote-2"), args: [{ key: "date", value: "2027-01-01" }], content: "Updated" },
    ]
    live = Transclude.instantiate(tpl, "2026-12-31", "v1", day1_refs)
    pinned = Transclude.pin_snapshot(live)
    reopened = Transclude.reopen(pinned, "2027-01-01", day2_refs)
    (match pinned.mode { Transclude.EditMode.Pinned => Bool.True, _ => Bool.False })
        and Str.contains(pinned.source_body, "sha=\"")
        and reopened.rendered_body == "Banner: Original"
        and reopened.manifest.instantiation_sha == pinned.manifest.instantiation_sha
}

expect {
    # Named args affect SHA, while arg ordering does NOT change SHA.
    tpl = "@ref(target=\"note:spec\")"
    refs_ab = [
        { ref: "note:spec", target_sha: "abc", args: [{ key: "a", value: "1" }, { key: "b", value: "2" }], content: "X" },
    ]
    refs_ba = [
        { ref: "note:spec", target_sha: "abc", args: [{ key: "b", value: "2" }, { key: "a", value: "1" }], content: "X" },
    ]
    refs_diff = [
        { ref: "note:spec", target_sha: "abc", args: [{ key: "a", value: "99" }, { key: "b", value: "2" }], content: "X" },
    ]
    m_ab = Transclude.build_manifest(tpl, "2026-12-31", "v1", refs_ab)
    m_ba = Transclude.build_manifest(tpl, "2026-12-31", "v1", refs_ba)
    m_diff = Transclude.build_manifest(tpl, "2026-12-31", "v1", refs_diff)
    m_ab.instantiation_sha == m_ba.instantiation_sha
        and m_ab.instantiation_sha != m_diff.instantiation_sha
}

expect {
    # edit_template preserves live @ref directives and recomputes template_sha.
    tpl1 = "Header\n@ref(target=\"note:a\")"
    tpl2 = "New Header\n@ref(target=\"note:a\")"
    refs = [{ ref: "note:a", target_sha: "sha1", args: [], content: "Body" }]
    s1 = Transclude.pin_snapshot(Transclude.instantiate(tpl1, "2026-12-31", "v1", refs))
    s2 = Transclude.edit_template(s1, tpl2)
    (match s2.mode { Transclude.EditMode.Template => Bool.True, _ => Bool.False })
        and s2.rendered_body == "New Header\nBody"
        and s2.manifest.template_sha != s1.manifest.template_sha
        and s2.manifest.instantiation_sha != s1.manifest.instantiation_sha
}

expect {
    # Cycle detection & max_depth enforcement.
    ok_res = Transclude.check_cycle("note:c", ["note:a", "note:b"], 2, 4)
    cyc_res = Transclude.check_cycle("note:a", ["note:a", "note:b"], 2, 4)
    depth_res = Transclude.check_cycle("note:c", ["note:a"], 5, 4)
    (match ok_res {
        Ok({}) => Bool.True
        _ => Bool.False
    })
        and (match cyc_res {
            Err(Transclude.ResolveError.CycleDetected(t)) => t == "note:a"
            _ => Bool.False
        })
        and (match depth_res {
            Err(Transclude.ResolveError.MaxDepthExceeded(d)) => d == 4
            _ => Bool.False
        })
}

expect {
    # Canonicalizing @ref named-arg order inside template_body yields identical
    # template_sha and instantiation_sha while preserving prose, [[...]], ![[...]],
    # and escaped directives verbatim.
    tpl_ab = "Intro [[issue:ID-1]] ![[note:arch]] \\@ref(target=\"qotd\", b=\"2\", a=\"1\") \\[[raw]] \\![[emb]] @ref(target=\"qotd\", a=\"1\", b=\"2\")"
    tpl_ba = "Intro [[issue:ID-1]] ![[note:arch]] \\@ref(target=\"qotd\", b=\"2\", a=\"1\") \\[[raw]] \\![[emb]] @ref(target=\"qotd\", b=\"2\", a=\"1\")"
    expected_canon = "Intro [[issue:ID-1]] ![[note:arch]] \\@ref(target=\"qotd\", b=\"2\", a=\"1\") \\[[raw]] \\![[emb]] @ref(target=\"qotd\", a=\"1\", b=\"2\")"
    refs = [
        { ref: "qotd", target_sha: "sha_qotd", args: [{ key: "a", value: "1" }, { key: "b", value: "2" }], content: "ok" },
    ]
    m_ab = Transclude.build_manifest(tpl_ab, "2026-12-31", "v1", refs)
    m_ba = Transclude.build_manifest(tpl_ba, "2026-12-31", "v1", refs)
    Transclude.canonicalize_template_body(tpl_ba) == expected_canon
        and m_ab.template_sha == m_ba.template_sha
        and m_ab.instantiation_sha == m_ba.instantiation_sha
}

expect {
    # Duplicate targets with different args are preserved distinctly in manifest
    # sorting and resolved distinctly when rendering and pinning.
    tpl = "A=@ref(target=\"qotd\", mode=\"short\") B=@ref(target=\"qotd\", mode=\"full\")"
    ref_full = { ref: "qotd", target_sha: "sha_full", args: [{ key: "mode", value: "full" }], content: "FULL" }
    ref_short = { ref: "qotd", target_sha: "sha_short", args: [{ key: "mode", value: "short" }], content: "SHORT" }
    snap_1 = Transclude.instantiate(tpl, "2026-12-31", "v1", [ref_full, ref_short])
    snap_2 = Transclude.instantiate(tpl, "2026-12-31", "v1", [ref_short, ref_full])
    pinned = Transclude.pin_snapshot(snap_1)
    snap_1.rendered_body == "A=SHORT B=FULL"
        and snap_2.rendered_body == "A=SHORT B=FULL"
        and List.len(snap_1.manifest.resolved_refs) == 2
        and snap_1.manifest.instantiation_sha == snap_2.manifest.instantiation_sha
        and (match List.get(snap_1.manifest.resolved_refs, 0) {
            Ok(first) => first.target_sha == "sha_full"
            Err(_) => Bool.False
        })
        and (match List.get(snap_1.manifest.resolved_refs, 1) {
            Ok(second) => second.target_sha == "sha_short"
            Err(_) => Bool.False
        })
        and pinned.source_body == "A=@ref(target=\"qotd\", mode=\"short\", sha=\"sha_short\") B=@ref(target=\"qotd\", mode=\"full\", sha=\"sha_full\")"
}

expect {
    # Re-pinning an already-pinned embed ![[target|sha=old]] (and an embed whose
    # ResolvedRef.args already contains sha=old) emits exactly one updated sha=new.
    tpl_pipe = "Intro ![[target|sha=old]]"
    tpl_mode = "Intro ![[target|mode=short|sha=old]]"
    tpl_plain = "Intro ![[target]]"
    ref_new = {
        ref: "target",
        target_sha: "new",
        args: [{ key: "sha", value: "old" }],
        content: "Fresh content",
    }
    p_pipe = Transclude.pin_snapshot(Transclude.instantiate(tpl_pipe, "2026-12-31", "v1", [ref_new]))
    p_mode = Transclude.pin_snapshot(Transclude.instantiate(tpl_mode, "2026-12-31", "v1", [ref_new]))
    p_plain = Transclude.pin_snapshot(Transclude.instantiate(tpl_plain, "2026-12-31", "v1", [ref_new]))
    p_pipe.source_body == "Intro @ref(target=\"target\", sha=\"new\")"
        and p_mode.source_body == "Intro @ref(target=\"target\", mode=\"short\", sha=\"new\")"
        and p_plain.source_body == "Intro @ref(target=\"target\", sha=\"new\")"
        and !Str.contains(p_pipe.source_body, "sha=\"old\"")
        and List.len(Str.split_on(p_pipe.source_body, "sha=")) == 2
        and List.len(Str.split_on(p_plain.source_body, "sha=")) == 2
}

expect {
    # resolve_local_entries builds deterministic BLAKE3 ResolvedRefs and daily rollover updates SHA.
    day1 = Transclude.resolve_local_entries([
        { ref_id: "id.vault/v1:note:alpha", content: "Alpha body", updated_date: "2026-12-31" },
        { ref_id: "  ", content: "Ignored empty ref_id", updated_date: "2026-12-31" },
        { ref_id: "id.qotd/v1:daily:quote", content: "Quote day 1", updated_date: "2026-12-31" },
    ])
    day2 = Transclude.resolve_local_entries([
        { ref_id: "id.vault/v1:note:alpha", content: "Alpha body", updated_date: "2026-12-31" },
        { ref_id: "id.qotd/v1:daily:quote", content: "Quote day 2", updated_date: "2027-01-01" },
    ])
    tpl = "Banner: @ref(target=\"id.qotd/v1:daily:quote\")\nNote: ![[id.vault/v1:note:alpha]]"
    s1 = Transclude.instantiate(tpl, "2026-12-31", "v1", day1)
    s2 = Transclude.reopen(s1, "2027-01-01", day2)
    scoped = Transclude.resolve_for_body("Only ![[id.vault/v1:note:alpha]]", [
        { ref_id: "id.vault/v1:note:alpha", content: "Alpha body", updated_date: "2026-12-31" },
        { ref_id: "id.vault/v1:note:other", content: "Other body", updated_date: "2026-12-31" },
    ])
    List.len(day1) == 2
        and List.len(scoped) == 1
        and s1.rendered_body == "Banner: Quote day 1\nNote: Alpha body"
        and s2.rendered_body == "Banner: Quote day 2\nNote: Alpha body"
        and s1.manifest.instantiation_sha != s2.manifest.instantiation_sha
}

expect {
    # Multi-ref re-pinning strips sha from both directive and resolved-ref args so
    # each parameterized directive matches its own ref instead of falling back to first.
    tpl = "A=@ref(target=\"qotd\", mode=\"short\", sha=\"old1\") B=@ref(target=\"qotd\", mode=\"full\", sha=\"old2\")"
    ref_short = { ref: "qotd", target_sha: "sha_short_new", args: [{ key: "mode", value: "short" }], content: "SHORT" }
    ref_full = { ref: "qotd", target_sha: "sha_full_new", args: [{ key: "mode", value: "full" }], content: "FULL" }
    snap_sf = Transclude.instantiate(tpl, "2026-12-31", "v1", [ref_short, ref_full])
    snap_fs = Transclude.instantiate(tpl, "2026-12-31", "v1", [ref_full, ref_short])
    pinned_sf = Transclude.pin_snapshot(snap_sf)
    pinned_fs = Transclude.pin_snapshot(snap_fs)
    ref_short_stale = { ref: "qotd", target_sha: "sha_short_v3", args: [{ key: "mode", value: "short" }, { key: "sha", value: "older_s" }], content: "SHORT3" }
    ref_full_stale = { ref: "qotd", target_sha: "sha_full_v3", args: [{ key: "mode", value: "full" }, { key: "sha", value: "older_f" }], content: "FULL3" }
    snap_stale = Transclude.instantiate(tpl, "2026-12-31", "v1", [ref_full_stale, ref_short_stale])
    pinned_stale = Transclude.pin_snapshot(snap_stale)
    expected_pinned = "A=@ref(target=\"qotd\", mode=\"short\", sha=\"sha_short_new\") B=@ref(target=\"qotd\", mode=\"full\", sha=\"sha_full_new\")"
    snap_sf.rendered_body == "A=SHORT B=FULL"
        and snap_fs.rendered_body == "A=SHORT B=FULL"
        and pinned_sf.source_body == expected_pinned
        and pinned_fs.source_body == expected_pinned
        and snap_stale.rendered_body == "A=SHORT3 B=FULL3"
        and pinned_stale.source_body == "A=@ref(target=\"qotd\", mode=\"short\", sha=\"sha_short_v3\") B=@ref(target=\"qotd\", mode=\"full\", sha=\"sha_full_v3\")"
}

expect {
    # Escaped directives preceding identical live directives stay literal while ONLY
    # the live directive is rendered and pinned (for both @ref(...) and ![[...]]).
    ref_live = [{ ref: "quote:today", target_sha: "sha_live", args: [], content: "LIVE_QUOTE" }]
    at_tpl = "Example \\@ref(target=\"quote:today\") -> Live @ref(target=\"quote:today\")"
    at_snap = Transclude.instantiate(at_tpl, "2026-12-31", "v1", ref_live)
    at_pin = Transclude.pin_snapshot(at_snap)
    emb_tpl = "Example \\![[quote:today]] -> Live ![[quote:today]]"
    emb_snap = Transclude.instantiate(emb_tpl, "2026-12-31", "v1", ref_live)
    emb_pin = Transclude.pin_snapshot(emb_snap)
    # Odd (3) backslashes remain escaped; even (2) backslashes denote literal backslash + live directive.
    triple_tpl = "Esc \\\\\\@ref(target=\"quote:today\") -> Live @ref(target=\"quote:today\")"
    triple_snap = Transclude.instantiate(triple_tpl, "2026-12-31", "v1", ref_live)
    double_tpl = "Slash \\\\@ref(target=\"quote:today\")"
    double_snap = Transclude.instantiate(double_tpl, "2026-12-31", "v1", ref_live)
    at_snap.rendered_body == "Example \\@ref(target=\"quote:today\") -> Live LIVE_QUOTE"
        and at_pin.source_body == "Example \\@ref(target=\"quote:today\") -> Live @ref(target=\"quote:today\", sha=\"sha_live\")"
        and emb_snap.rendered_body == "Example \\![[quote:today]] -> Live LIVE_QUOTE"
        and emb_pin.source_body == "Example \\![[quote:today]] -> Live @ref(target=\"quote:today\", sha=\"sha_live\")"
        and triple_snap.rendered_body == "Esc \\\\\\@ref(target=\"quote:today\") -> Live LIVE_QUOTE"
        and double_snap.rendered_body == "Slash \\\\LIVE_QUOTE"
}

expect {
    # Single-pass scanner prevents cross-contamination between substituted content
    # and subsequent live directives (trailing `\` and literal directive text).
    bs_refs = [
        { ref: "a", target_sha: "sa", args: [], content: "path\\" },
        { ref: "b", target_sha: "sb", args: [], content: "OK_B" },
    ]
    bs_snap = Transclude.instantiate("@ref(target=\"a\")@ref(target=\"b\")", "2027-01-02", "v1", bs_refs)
    lit_refs = [
        { ref: "a", target_sha: "sa", args: [], content: "literal @ref(target=\"b\") here" },
        { ref: "b", target_sha: "sb", args: [], content: "REPLACED_B" },
    ]
    lit_snap = Transclude.instantiate("@ref(target=\"a\") | @ref(target=\"b\")", "2027-01-02", "v1", lit_refs)
    bs_snap.rendered_body == "path\\OK_B"
        and lit_snap.rendered_body == "literal @ref(target=\"b\") here | REPLACED_B"
}




