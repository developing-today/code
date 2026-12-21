## Presentation of an editable draft, not transport authorization.
Composer := {}.{
    Access := [Writable, NoConversation, ReadOnly, Sending].{}
    Status := [Ready, NoConversation, ReadOnly, AlreadySending, Empty, TooLong].{}
    Panel := { bytes : U64, remaining : U64, overflow : U64, status : Status }.{}
    Failure := [BadLimit].{}

    ## UTF-8 byte count includes whitespace and newlines exactly as entered.
    ## The supplied host state takes precedence over draft validation.
    ## No draft is rewritten, truncated, sent, or retained.
    project : Str, U64, Access -> Try(Panel, Failure)
    project = |draft, max_bytes, access| {
        if max_bytes == 0 or max_bytes > 4096 { Err(Failure.BadLimit) }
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
}
