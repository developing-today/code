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
            remaining = if bytes > max_bytes { 0 } else { max_bytes - bytes }
            overflow = if bytes > max_bytes { bytes - max_bytes } else { 0 }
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
}
