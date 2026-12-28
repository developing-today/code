## Platform-neutral ASCII case-insensitive substring and multi-token list filtering.
Filter := {}.{
    ## Split a trimmed query on ASCII spaces, dropping empty runs.
    query_tokens : Str -> List(Str)
    query_tokens = |query| {
        trimmed = Str.trim(query)
        if Str.is_empty(trimmed) {
            []
        } else {
            List.keep_if(Str.split_on(trimmed, " "), |tok| !Str.is_empty(tok))
        }
    }

    ## True when `text` starts with `prefix` under ASCII case-insensitive comparison.
    starts_with_ci : Str, Str -> Bool
    starts_with_ci = |text, prefix| {
        hay = to_lower_bytes(text)
        ned = to_lower_bytes(prefix)
        if List.len(ned) > List.len(hay) {
            Bool.False
        } else {
            matches_at(hay, ned, 0, 0)
        }
    }

    ## True when `text` ends with `suffix` under ASCII case-insensitive comparison.
    ends_with_ci : Str, Str -> Bool
    ends_with_ci = |text, suffix| {
        hay = to_lower_bytes(text)
        ned = to_lower_bytes(suffix)
        hay_len = List.len(hay)
        ned_len = List.len(ned)
        if ned_len > hay_len {
            Bool.False
        } else {
            matches_at(hay, ned, hay_len - ned_len, 0)
        }
    }

    ## True when `needle` occurs anywhere in `text` under ASCII case-insensitive comparison.
    contains_ci : Str, Str -> Bool
    contains_ci = |text, needle| {
        hay = to_lower_bytes(text)
        ned = to_lower_bytes(needle)
        hay_len = List.len(hay)
        ned_len = List.len(ned)
        if ned_len == 0 {
            Bool.True
        } else if ned_len > hay_len {
            Bool.False
        } else {
            find_from(hay, ned, 0, hay_len - ned_len)
        }
    }

    ## True when every whitespace-delimited token in `query` occurs in `text` (ASCII case-insensitive).
    ## Empty or whitespace-only queries match every item.
    matches_query : Str, Str -> Bool
    matches_query = |text, query| {
        tokens = query_tokens(query)
        List.all(tokens, |tok| contains_ci(text, tok))
    }

    ## Return ascending zero-based indices of `items` matching `query`.
    matching_indices : List(Str), Str -> List(U64)
    matching_indices = |items, query| {
        tokens = query_tokens(query)
        var $idx = 0
        var $out = []
        for item in items {
            if List.all(tokens, |tok| contains_ci(item, tok)) {
                $out = List.append($out, $idx)
            }
            $idx = $idx + 1
        }
        $out
    }

    ## Count how many entries in `items` match `query`.
    match_count : List(Str), Str -> U64
    match_count = |items, query| List.len(matching_indices(items, query))

    ## First zero-based index in `items` matching `query`, or `Err(NoMatch)`.
    first_match : List(Str), Str -> Try(U64, [NoMatch])
    first_match = |items, query| {
        match List.first(matching_indices(items, query)) {
            Ok(idx) => Ok(idx)
            Err(_) => Err(NoMatch)
        }
    }

    ## Filter `items` by `query`, preserving original order.
    filter_items : List(Str), Str -> List(Str)
    filter_items = |items, query| {
        tokens = query_tokens(query)
        List.keep_if(items, |item| List.all(tokens, |tok| contains_ci(item, tok)))
    }
}

lower_ascii_byte : U8 -> U8
lower_ascii_byte = |b| if b >= 65 and b <= 90 { b + 32 } else { b }

to_lower_bytes : Str -> List(U8)
to_lower_bytes = |s| List.map(Str.to_utf8(s), lower_ascii_byte)

matches_at : List(U8), List(U8), U64, U64 -> Bool
matches_at = |hay, ned, start, offset| {
    if offset >= List.len(ned) {
        Bool.True
    } else {
        hb = List.get(hay, start + offset) ?? 0
        nb = List.get(ned, offset) ?? 1
        if hb == nb {
            matches_at(hay, ned, start, offset + 1)
        } else {
            Bool.False
        }
    }
}

find_from : List(U8), List(U8), U64, U64 -> Bool
find_from = |hay, ned, pos, max_pos| {
    if matches_at(hay, ned, pos, 0) {
        Bool.True
    } else if pos >= max_pos {
        Bool.False
    } else {
        find_from(hay, ned, pos + 1, max_pos)
    }
}

expect Filter.starts_with_ci("RocPlatform", "roc") == Bool.True
expect Filter.starts_with_ci("Roc", "RocPlatform") == Bool.False
expect Filter.ends_with_ci("ByteSize.roc", ".ROC") == Bool.True
expect Filter.ends_with_ci("ByteSize.roc", ".rs") == Bool.False
expect Filter.contains_ci("Hello World", "WORLD") == Bool.True
expect Filter.contains_ci("Hello World", "") == Bool.True
expect Filter.contains_ci("Hello", "Hello!") == Bool.False
expect Filter.query_tokens("  roc   SYNC  ") == ["roc", "SYNC"]
expect Filter.matches_query("id-sync VectorClock.roc", "SYNC vector") == Bool.True
expect Filter.matches_query("id-sync VectorClock.roc", "sync runtime") == Bool.False
expect Filter.matches_query("anything", "   ") == Bool.True
expect {
    items = ["Alpha Sync", "Beta Runtime", "Gamma Sync Core"]
    Filter.matching_indices(items, "sync") == [0, 2]
        and Filter.match_count(items, "sync") == 2
        and Filter.first_match(items, "runtime") == Ok(1)
        and Filter.first_match(items, "missing") == Err(NoMatch)
        and Filter.filter_items(items, "sync core") == ["Gamma Sync Core"]
}
