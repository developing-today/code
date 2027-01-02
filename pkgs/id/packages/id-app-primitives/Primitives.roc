import foundation.JsonString
import foundation.Slug

## Commonly published internal/shared primitives for ID apps.
##
## Exposed as a pure-Roc package so apps call the real canonical functions
## rather than duplicating or drifting on:
## - Legacy competitor alias normalization (`obsidian` -> `vault`, etc.)
## - Cross-app canonical URI formatting and parsing (`id.<app>/v1:<kind>:<id>`)
## - Deterministic `hash_seed` matching `qotd`'s daily seed behavior
## - Slug normalization and safe `[[ref]]` / `![[ref]]` extraction
Primitives := {}.{
    AppRef := {
        app_id : Str,
        version : Str,
        kind : Str,
        id : Str,
        canonical : Str,
    }.{}

    ## Map legacy competitor app IDs to their canonical post-M3 app IDs.
    ## Always lowercases ASCII letters first. Unknown IDs pass through lowercase.
    canonical_app_id : Str -> Str
    canonical_app_id = |raw| {
        lower = lower_ascii(trim_ascii(raw))
        match lower {
            "obsidian" => "vault"
            "jira" => "issue-board"
            "notion" => "workspace-pages"
            "phpbb" => "forums"
            "twitter" => "microblog"
            "instagram" => "photo-feed"
            "pastebin" => "paste-vault"
            "pastebin-snippet" => "snippet-share"
            other => other
        }
    }

    ## Build a canonical cross-app URI: `id.<canonical_app>/v1:<kind>:<id>`.
    canonical_uri : Str, Str, Str -> Str
    canonical_uri = |app_id, kind, id| {
        c_app = canonical_app_id(app_id)
        c_kind = lower_ascii(trim_ascii(kind))
        c_id = trim_ascii(id)
        "id.${c_app}/v1:${c_kind}:${c_id}"
    }

    ## Parse a cross-app URI (`id.<app>/<version>:<kind>:<id>`) and normalize
    ## any legacy competitor app alias into its canonical form.
    parse_uri : Str -> Try(AppRef, [InvalidUri])
    parse_uri = |raw| {
        trimmed = trim_ascii(raw)
        if !Str.starts_with(trimmed, "id.") {
            Err(InvalidUri)
        } else {
            after_prefix = drop_first_bytes(trimmed, 3)
            match Str.split_first(after_prefix, "/") {
                Err(_) => Err(InvalidUri)
                Ok({ before: app_raw, after: rest }) => {
                    if app_raw == "" {
                        Err(InvalidUri)
                    } else {
                        match Str.split_first(rest, ":") {
                            Err(_) => Err(InvalidUri)
                            Ok({ before: version, after: kind_and_id }) => {
                                if version == "" {
                                    Err(InvalidUri)
                                } else {
                                    match Str.split_first(kind_and_id, ":") {
                                        Err(_) => Err(InvalidUri)
                                        Ok({ before: kind_raw, after: id_raw }) => {
                                            if kind_raw == "" or id_raw == "" {
                                                Err(InvalidUri)
                                            } else {
                                                app_id = canonical_app_id(app_raw)
                                                kind = lower_ascii(kind_raw)
                                                canonical = "id.${app_id}/${version}:${kind}:${id_raw}"
                                                Ok({ app_id, version, kind, id: id_raw, canonical })
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    ## Rewrite a URI string if it uses a legacy app alias; otherwise return it trimmed.
    canonicalize_uri : Str -> Str
    canonicalize_uri = |raw| match parse_uri(raw) {
        Ok(ref) => ref.canonical
        Err(_) => trim_ascii(raw)
    }

    ## Deterministic string hash matching `pkgs/id/apps/qotd/core/App.roc` (`hash_seed`).
    hash_seed : Str -> U64
    hash_seed = |seed_str| {
        bytes = Str.to_utf8(seed_str)
        List.fold(bytes, 5381, |acc, b| {
            ((acc * 33) + b.to_u64() + 17) % 1000000007
        })
    }

    ## Normalize arbitrary text into a lowercase ASCII hyphen-delimited slug.
    normalize_slug : Str -> Try(Str, [Empty])
    normalize_slug = |raw| Slug.normalize(raw)

    ## Normalize a slug, returning `fallback` when no ASCII alphanumeric characters exist.
    normalize_slug_or : Str, Str -> Str
    normalize_slug_or = |raw, fallback| match Slug.normalize(raw) {
        Ok(s) => s
        Err(Empty) => fallback
    }

    ## Safely extract inner target strings from `[[target]]` and `![[target]]` refs.
    ## Ignores unclosed brackets, empty targets, and refs containing newlines.
    extract_refs : Str -> List(Str)
    extract_refs = |text| {
        bytes = Str.to_utf8(text)
        extract_refs_at(bytes, 0, List.len(bytes), [])
    }

    ## Lowercase ASCII characters in a UTF-8 string.
    lower_ascii : Str -> Str
    lower_ascii = |text| {
        out = List.map(Str.to_utf8(text), |b| if b >= 65 and b <= 90 { b + 32 } else { b })
        bytes_to_str(out)
    }

    ## Trim leading and trailing ASCII whitespace (space, tab, LF, CR).
    trim_ascii : Str -> Str
    trim_ascii = |text| {
        bytes = Str.to_utf8(text)
        start = skip_ws_left(bytes, 0, List.len(bytes))
        end = skip_ws_right(bytes, List.len(bytes))
        if end <= start {
            ""
        } else {
            bytes_to_str(List.sublist(bytes, { start, len: end - start }))
        }
    }

    ## Quote text as an RFC 8259 JSON string literal via `id-foundation`.
    json_quote : Str -> Str
    json_quote = |text| JsonString.quote(text)

    ## Format a single tab-delimited ID-graph triple line (`subject\tpredicate\tvalue_json`).
    graph_triple : Str, Str, Str -> Str
    graph_triple = |subject, predicate, obj_json| "${subject}\t${predicate}\t${obj_json}"
}

extract_refs_at : List(U8), U64, U64, List(Str) -> List(Str)
extract_refs_at = |bytes, i, len, acc| {
    if i + 3 >= len {
        acc
    } else if byte_at(bytes, i) == 91 and byte_at(bytes, i + 1) == 91 {
        # Skip escaped `\[[` when preceded by backslash.
        if i > 0 and byte_at(bytes, i - 1) == 92 {
            extract_refs_at(bytes, i + 2, len, acc)
        } else {
            match find_close_brackets(bytes, i + 2, len) {
                Ok(close_idx) => {
                    inner = Primitives.trim_ascii(bytes_to_str(List.sublist(bytes, { start: i + 2, len: close_idx - (i + 2) })))
                    next_acc = if inner == "" { acc } else { List.append(acc, inner) }
                    extract_refs_at(bytes, close_idx + 2, len, next_acc)
                }
                Err(_) => acc
            }
        }
    } else {
        extract_refs_at(bytes, i + 1, len, acc)
    }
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

drop_first_bytes : Str, U64 -> Str
drop_first_bytes = |text, count| {
    bytes = Str.to_utf8(text)
    len = List.len(bytes)
    if count >= len {
        ""
    } else {
        bytes_to_str(List.sublist(bytes, { start: count, len: len - count }))
    }
}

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
    Primitives.canonical_app_id("obsidian") == "vault"
        and Primitives.canonical_app_id("JIRA") == "issue-board"
        and Primitives.canonical_app_id("notion") == "workspace-pages"
        and Primitives.canonical_app_id("phpbb") == "forums"
        and Primitives.canonical_app_id("twitter") == "microblog"
        and Primitives.canonical_app_id("instagram") == "photo-feed"
        and Primitives.canonical_app_id("pastebin") == "paste-vault"
        and Primitives.canonical_app_id("pastebin-snippet") == "snippet-share"
        and Primitives.canonical_app_id("qotd") == "qotd"
}

expect {
    Primitives.canonical_uri("obsidian", "NOTE", "daily-log") == "id.vault/v1:note:daily-log"
        and Primitives.canonicalize_uri("id.jira/v1:issue:ID-42") == "id.issue-board/v1:issue:ID-42"
        and Primitives.canonicalize_uri("id.notion/v1:page:arch") == "id.workspace-pages/v1:page:arch"
}

expect {
    match Primitives.parse_uri("id.obsidian/v1:note:welcome") {
        Ok(ref) =>
            ref.app_id == "vault"
                and ref.version == "v1"
                and ref.kind == "note"
                and ref.id == "welcome"
                and ref.canonical == "id.vault/v1:note:welcome"
        Err(_) => Bool.False
    }
}

expect {
    match Primitives.parse_uri("not-a-uri") {
        Err(InvalidUri) => Bool.True
        Ok(_) => Bool.False
    }
}

expect {
    # Matches qotd/core/App.roc hash_seed formula directly.
    h1 = Primitives.hash_seed("2026-12-31")
    h2 = Primitives.hash_seed("2026-12-31")
    h3 = Primitives.hash_seed("2027-01-01")
    h1 == h2 and h1 != h3 and h1 < 1000000007
}

expect {
    match Primitives.normalize_slug("  Hello, World! 2026  ") {
        Ok(s) => s == "hello-world-2026"
        Err(_) => Bool.False
    }
        and Primitives.normalize_slug_or("!!!", "untitled") == "untitled"
}

expect {
    refs = Primitives.extract_refs("See [[issue:ID-1]] and ![[note:daily]] plus \\[[escaped]] and [[]]")
    refs == ["issue:ID-1", "note:daily"]
}

expect {
    Primitives.json_quote("hello \"world\"") == "\"hello \\\"world\\\"\""
        and Primitives.graph_triple("id.vault/v1:note:a", "type", Primitives.json_quote("note")) == "id.vault/v1:note:a\ttype\t\"note\""
}
