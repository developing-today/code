## Total guard helpers for optional `wants` capabilities.
## Apps wrap optional capability results with these helpers so a refused,
## denied, or missing capability skips cleanly and the app keeps working.
OptionalCap := {}.{
    ## Apply `on_granted` when an optional capability is available; otherwise
    ## return `fallback` without crashing or halting the app.
    with_optional : [Granted(val), Refused({ code : Str }), Unavailable], (val -> a), a -> a
    with_optional = |cap, on_granted, fallback| match cap {
        Granted(v) => on_granted(v)
        Refused(_) => fallback
        Unavailable => fallback
    }

    ## Alias for `with_optional` when checking optional capability presence.
    when_granted : [Granted(val), Refused({ code : Str }), Unavailable], (val -> a), a -> a
    when_granted = |cap, on_granted, fallback| with_optional(cap, on_granted, fallback)

    ## Return the fallback value when a capability was refused or unavailable,
    ## keeping the granted value unchanged otherwise.
    fallback_on_refused : [Granted(a), Refused({ code : Str }), Unavailable], a -> a
    fallback_on_refused = |cap, fallback| match cap {
        Granted(v) => v
        Refused(_) => fallback
        Unavailable => fallback
    }

    ## Convert a standard `Try(val, err)` result into an optional capability tag.
    from_try : Try(val, err) -> [Granted(val), Refused({ code : Str }), Unavailable]
    from_try = |res| match res {
        Ok(v) => Granted(v)
        Err(_) => Unavailable
    }

    ## Whether the optional capability was granted.
    is_granted : [Granted(val), Refused({ code : Str }), Unavailable] -> Bool
    is_granted = |cap| match cap {
        Granted(_) => Bool.True
        Refused(_) => Bool.False
        Unavailable => Bool.False
    }
}
