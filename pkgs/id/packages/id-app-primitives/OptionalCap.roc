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

    ## Guard an optional `wants` payload: return `payload` when enabled, or
    ## `"{}"` when disabled/unsupported on the current surface.
    guard_wants : Bool, Str -> Str
    guard_wants = |enabled, payload|
        if enabled and payload != "" {
            payload
        } else {
            "{}"
        }

    ## Construct a tagged optional capability result from a grant flag and code.
    optional_result : Bool, val, Str -> [Granted(val), Refused({ code : Str }), Unavailable]
    optional_result = |granted, value, refusal_code|
        if granted {
            Granted(value)
        } else if refusal_code == "" {
            Unavailable
        } else {
            Refused({ code: refusal_code })
        }
}

expect {
    g = OptionalCap.optional_result(Bool.True, 42, "")
    r = OptionalCap.optional_result(Bool.False, 0, "denied")
    u = OptionalCap.optional_result(Bool.False, 0, "")
    OptionalCap.is_granted(g)
    and !OptionalCap.is_granted(r)
    and !OptionalCap.is_granted(u)
    and OptionalCap.with_optional(g, |n| n + 1, 0) == 43
    and OptionalCap.with_optional(r, |n| n + 1, 9) == 9
    and OptionalCap.fallback_on_refused(u, 7) == 7
    and OptionalCap.guard_wants(Bool.True, "{\"v\":1}") == "{\"v\":1}"
    and OptionalCap.guard_wants(Bool.False, "{\"v\":1}") == "{}"
    and OptionalCap.guard_wants(Bool.True, "") == "{}"
}

