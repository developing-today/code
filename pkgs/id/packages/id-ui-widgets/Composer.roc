## Presentation of an editable draft, not transport authorization.
Composer := {}.{
    Access := [Writable, NoConversation, ReadOnly, Sending].{}
    Status := [Ready, NoConversation, ReadOnly, AlreadySending, Empty, TooLong].{}
    Panel := { bytes : U64, remaining : U64, overflow : U64, status : Status }.{}
    Failure := [BadLimit].{}

    ## Hard upper byte limit enforced by project.
    max_limit : U64
    max_limit = 4096

    ## UTF-8 byte count includes whitespace and newlines exactly as entered.
    ## The supplied host state takes precedence over draft validation.
    ## No draft is rewritten, truncated, sent, or retained.
    project : Str, U64, Access -> Try(Panel, Failure)
    project = |draft, max_bytes, access| {
        if max_bytes == 0 or max_bytes > max_limit { Err(Failure.BadLimit) }
        else {
            bytes = List.len(Str.to_utf8(draft))
            budget = byte_budget(bytes, max_bytes)
            remaining = budget.remaining
            overflow = budget.overflow
            status = match access {
                Access.NoConversation => Status.NoConversation
                Access.ReadOnly => Status.ReadOnly
                Access.Sending => Status.AlreadySending
                Access.Writable => if overflow > 0 { Status.TooLong }
                    else if Str.trim(draft) == "" { Status.Empty } else { Status.Ready }
            }
            Ok({ bytes, remaining, overflow, status })
        }
    }

    ReplacementBudget := { bytes : U64, remaining : U64, overflow : U64 }.{}
    ReplacementFailure := [BadLimit, InvalidRange, SplitCodepoint].{}

    ## Preview replacing [start, end) byte offsets without building a draft.
    ## UTF-8 codepoint boundaries are required; these are not grapheme offsets.
    replacement_budget : Str, U64, U64, Str, U64 -> Try(ReplacementBudget, ReplacementFailure)
    replacement_budget = |draft, start, end, insertion, max_bytes| {
        if max_bytes == 0 or max_bytes > max_limit { Err(ReplacementFailure.BadLimit) }
        else {
            encoded = Str.to_utf8(draft)
            length = List.len(encoded)
            if start > end or end > length { Err(ReplacementFailure.InvalidRange) }
            else if !byte_boundary(encoded, start) or !byte_boundary(encoded, end) {
                Err(ReplacementFailure.SplitCodepoint)
            } else {
                bytes = length - (end - start) + List.len(Str.to_utf8(insertion))
                Ok(byte_budget(bytes, max_bytes))
            }
        }
    }

    ## Whether the projected panel is ready for submission.
    can_send : Panel -> Bool
    can_send = |panel| match panel.status {
        Status.Ready => Bool.True
        _ => Bool.False
    }

    ## Whether submission is blocked by host state rather than draft content.
    is_blocked : Panel -> Bool
    is_blocked = |panel| match panel.status {
        Status.NoConversation | Status.ReadOnly | Status.AlreadySending => Bool.True
        _ => Bool.False
    }

    ## Whether the draft exceeds the configured byte limit.
    is_overflowing : Panel -> Bool
    is_overflowing = |panel| panel.overflow > 0

    ## Whether the draft is empty or whitespace-only while writable.
    is_empty : Panel -> Bool
    is_empty = |panel| match panel.status {
        Status.Empty => Bool.True
        _ => Bool.False
    }

    ## Whether the host access mode permits editing and submission.
    is_writable : Access -> Bool
    is_writable = |access| match access {
        Access.Writable => Bool.True
        _ => Bool.False
    }

    ## Whether `max_bytes` is within the supported `(0, max_limit]` range.
    is_valid_limit : U64 -> Bool
    is_valid_limit = |max_bytes| max_bytes > 0 and max_bytes <= max_limit

    ## Draft utilization in basis points (`0..=10_000`) relative to `max_bytes`.
    used_bps : Panel, U64 -> U64
    used_bps = |panel, max_bytes| {
        if max_bytes == 0 { 0 }
        else if panel.bytes >= max_bytes { 10_000 }
        else { panel.bytes * 10_000 / max_bytes }
    }
}

byte_boundary : List(U8), U64 -> Bool
byte_boundary = |bytes, offset| match List.get(bytes, offset) {
    Err(_) => Bool.True
    Ok(byte) => byte < 128 or byte >= 192
}

byte_budget : U64, U64 -> Composer.ReplacementBudget
byte_budget = |bytes, maximum| {
    remaining = if bytes > maximum { 0 } else { maximum - bytes }
    overflow = if bytes > maximum { bytes - maximum } else { 0 }
    { bytes, remaining, overflow }
}

expect {
    ready = Composer.project("hello", 16, Composer.Access.Writable) ?? crash "ready panel"
    empty = Composer.project("   ", 16, Composer.Access.Writable) ?? crash "empty panel"
    long = Composer.project("abcdef", 4, Composer.Access.Writable) ?? crash "long panel"
    sending = Composer.project("abcdef", 4, Composer.Access.Sending) ?? crash "sending panel"
    Composer.can_send(ready)
        and !Composer.is_blocked(ready)
        and !Composer.is_overflowing(ready)
        and ready.bytes == 5
        and ready.remaining == 11
        and !Composer.can_send(empty)
        and !Composer.is_blocked(empty)
        and match empty.status { Composer.Status.Empty => Bool.True, _ => Bool.False }
        and !Composer.can_send(long)
        and Composer.is_overflowing(long)
        and long.overflow == 2
        and long.remaining == 0
        and Composer.is_blocked(sending)
        and match sending.status { Composer.Status.AlreadySending => Bool.True, _ => Bool.False }
        and match Composer.project("hi", 0, Composer.Access.Writable) { Err(Composer.Failure.BadLimit) => Bool.True, _ => Bool.False }
        and match Composer.project("hi", Composer.max_limit + 1, Composer.Access.Writable) { Err(Composer.Failure.BadLimit) => Bool.True, _ => Bool.False }
        and Composer.is_empty(empty)
        and !Composer.is_empty(ready)
        and Composer.is_writable(Composer.Access.Writable)
        and !Composer.is_writable(Composer.Access.ReadOnly)
        and Composer.is_valid_limit(16)
        and !Composer.is_valid_limit(0)
        and !Composer.is_valid_limit(Composer.max_limit + 1)
        and Composer.used_bps(ready, 16) == 3125
        and Composer.used_bps(long, 4) == 10_000
        and Composer.used_bps(ready, 0) == 0
}
