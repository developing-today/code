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
        DirectiveKind.Embed => "![[${d.target}]]"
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
}

# --- Parsing helpers ---

parse_scan : List(U8), U64, U64, List(Transclude.Directive) -> Try(List(Transclude.Directive), Transclude.ParseError)
parse_scan = |bytes, i, len, acc| {
    if i >= len {
        Ok(acc)
    } else if starts_with_bytes(bytes, i, [64, 114, 101, 102, 40]) {
        # "@ref("
        if i > 0 and byte_at(bytes, i - 1) == 92 {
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
        if i > 0 and byte_at(bytes, i - 1) == 92 {
            parse_scan(bytes, i + 3, len, acc)
        } else {
            match find_close_brackets(bytes, i + 3, len) {
                Err(_) => Err(Transclude.ParseError.UnclosedDirective(slice_str(bytes, i, len - i)))
                Ok(close_idx) => {
                    raw = slice_str(bytes, i, close_idx + 2 - i)
                    target = trim_ascii(slice_str(bytes, i + 3, close_idx - (i + 3)))
                    if target == "" {
                        Err(Transclude.ParseError.MissingTarget(raw))
                    } else {
                        dir = { kind: Transclude.DirectiveKind.Embed, target, args: [], raw }
                        parse_scan(bytes, close_idx + 2, len, List.append(acc, dir))
                    }
                }
            }
        }
    } else if starts_with_bytes(bytes, i, [91, 91]) {
        # "[["
        if i > 0 and byte_at(bytes, i - 1) == 92 {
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
        if i > 0 and byte_at(bytes, i - 1) == 92 {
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
        if i > 0 and byte_at(bytes, i - 1) == 92 {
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
        if i > 0 and byte_at(bytes, i - 1) == 92 {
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
render_body = |source_body, refs| match Transclude.parse_directives(source_body) {
    Err(_) => source_body
    Ok(dirs) => List.fold(dirs, source_body, |acc, d| match d.kind {
        Transclude.DirectiveKind.Wikilink => acc
        Transclude.DirectiveKind.AtRef => match find_resolved(refs, d.target, d.args) {
            Ok(r) => Str.replace_first(acc, d.raw, r.content)
            Err(_) => acc
        }
        Transclude.DirectiveKind.Embed => match find_resolved(refs, d.target, d.args) {
            Ok(r) => Str.replace_first(acc, d.raw, r.content)
            Err(_) => acc
        }
    })
}

pin_directives_in_body : Str, List(Transclude.ResolvedRef) -> Str
pin_directives_in_body = |source_body, refs| match Transclude.parse_directives(source_body) {
    Err(_) => source_body
    Ok(dirs) => List.fold(dirs, source_body, |acc, d| match d.kind {
        Transclude.DirectiveKind.Wikilink => acc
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
                Str.replace_first(acc, d.raw, Transclude.format_directive(pinned_dir))
            }
            Err(_) => acc
        }
        Transclude.DirectiveKind.Embed => match find_resolved(refs, d.target, d.args) {
            Ok(r) => {
                pinned_dir = {
                    kind: Transclude.DirectiveKind.AtRef,
                    target: d.target,
                    args: List.append(r.args, { key: "sha", value: r.target_sha }),
                    raw: d.raw,
                }
                Str.replace_first(acc, d.raw, Transclude.format_directive(pinned_dir))
            }
            Err(_) => acc
        }
    })
}

find_resolved : List(Transclude.ResolvedRef), Str, List(Transclude.Arg) -> Try(Transclude.ResolvedRef, [NotFound])
find_resolved = |refs, target, args| {
    target_key = canonical_args_key(args)
    match find_resolved_exact(refs, target, target_key) {
        Ok(found) => Ok(found)
        Err(_) => find_resolved_by_ref(refs, target)
    }
}

find_resolved_exact : List(Transclude.ResolvedRef), Str, Str -> Try(Transclude.ResolvedRef, [NotFound])
find_resolved_exact = |refs, target, args_key| match refs {
    [] => Err(NotFound)
    [first, .. as rest] =>
        if first.ref == target and canonical_args_key(first.args) == args_key {
            Ok(first)
        } else {
            find_resolved_exact(rest, target, args_key)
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

