## Platform-neutral ASCII URL, file, and identifier slug normalization and validation.
Slug := {}.{
    ## Normalize arbitrary text into a lowercase ASCII hyphen-delimited slug.
    ## Collapses runs of non-alphanumeric bytes into a single `-` and trims edge hyphens.
    ## Returns `Err(Empty)` when no ASCII alphanumeric characters are present.
    normalize : Str -> Try(Str, [Empty])
    normalize = |raw| {
        bytes = Str.to_utf8(raw)
        var $out = []
        var $pending_dash = Bool.False
        for b in bytes {
            if b >= 65 and b <= 90 {
                if $pending_dash and !List.is_empty($out) {
                    $out = List.append($out, 45)
                }
                $out = List.append($out, b + 32)
                $pending_dash = Bool.False
            } else if (b >= 97 and b <= 122) or (b >= 48 and b <= 57) {
                if $pending_dash and !List.is_empty($out) {
                    $out = List.append($out, 45)
                }
                $out = List.append($out, b)
                $pending_dash = Bool.False
            } else {
                $pending_dash = Bool.True
            }
        }
        if List.is_empty($out) {
            Err(Empty)
        } else {
            Ok(Str.from_utf8_lossy($out))
        }
    }

    ## Normalize `raw` and enforce a maximum UTF-8 byte length (`max_len > 0`).
    normalize_bounded : Str, U64 -> Try(Str, [Empty, TooLong, InvalidLimit])
    normalize_bounded = |raw, max_len| {
        if max_len == 0 {
            Err(InvalidLimit)
        } else {
            match normalize(raw) {
                Err(Empty) => Err(Empty)
                Ok(slug) => {
                    if List.len(Str.to_utf8(slug)) > max_len {
                        Err(TooLong)
                    } else {
                        Ok(slug)
                    }
                }
            }
        }
    }

    ## Normalize `raw` and truncate to at most `max_len` bytes, stripping any trailing `-`.
    truncate : Str, U64 -> Try(Str, [Empty, InvalidLimit])
    truncate = |raw, max_len| {
        if max_len == 0 {
            Err(InvalidLimit)
        } else {
            match normalize(raw) {
                Err(Empty) => Err(Empty)
                Ok(slug) => {
                    cut = trim_trailing_dashes(List.take_first(Str.to_utf8(slug), max_len))
                    if List.is_empty(cut) {
                        Err(Empty)
                    } else {
                        Ok(Str.from_utf8_lossy(cut))
                    }
                }
            }
        }
    }

    ## True when `candidate` is already a canonical non-empty ASCII slug (`[a-z0-9]+(-[a-z0-9]+)*`).
    is_valid : Str -> Bool
    is_valid = |candidate| {
        bytes = Str.to_utf8(candidate)
        if List.is_empty(bytes) {
            Bool.False
        } else {
            var $ok = Bool.True
            var $prev_dash = Bool.True
            for b in bytes {
                if (b >= 97 and b <= 122) or (b >= 48 and b <= 57) {
                    $prev_dash = Bool.False
                } else if b == 45 {
                    if $prev_dash {
                        $ok = Bool.False
                    }
                    $prev_dash = Bool.True
                } else {
                    $ok = Bool.False
                }
            }
            $ok and !$prev_dash
        }
    }

    ## Join multiple segments into one normalized slug, skipping empty/non-alphanumeric segments.
    from_parts : List(Str) -> Try(Str, [Empty])
    from_parts = |parts| normalize(Str.join_with(parts, " "))
}

trim_trailing_dashes : List(U8) -> List(U8)
trim_trailing_dashes = |bytes| {
    match List.last(bytes) {
        Ok(45) => trim_trailing_dashes(List.drop_last(bytes, 1))
        _ => bytes
    }
}

expect Slug.normalize("Hello, Roc World!") == Ok("hello-roc-world")
expect Slug.normalize("  ---ID__v2.0--- ") == Ok("id-v2-0")
expect Slug.normalize("!!!") == Err(Empty)
expect Slug.normalize_bounded("Core Framework", 20) == Ok("core-framework")
expect Slug.normalize_bounded("Core Framework", 4) == Err(TooLong)
expect Slug.normalize_bounded("Core", 0) == Err(InvalidLimit)
expect Slug.truncate("hello-world-extra", 6) == Ok("hello")
expect Slug.truncate("hello-world", 11) == Ok("hello-world")
expect Slug.is_valid("roc-core-123") == Bool.True
expect Slug.is_valid("Roc-Core") == Bool.False
expect Slug.is_valid("-leading") == Bool.False
expect Slug.is_valid("trailing-") == Bool.False
expect Slug.is_valid("double--dash") == Bool.False
expect Slug.is_valid("") == Bool.False
expect Slug.from_parts(["ID", "Core", "v3"]) == Ok("id-core-v3")
expect Slug.from_parts(["", "---"]) == Err(Empty)
