## Pure monotonic fenced lease state machine portable across CLI, desktop, web, Android, and cloud hosts.
Lease := {}.{
    State := {
        holder : Str,
        token : U64,
        expires_at_ms : U64,
        next_token : U64,
    }.{}

    u64_max : U64
    u64_max = 18446744073709551615

    ## Initial unheld lease with fencing tokens starting at `1`.
    vacant : State
    vacant = {
        holder: "",
        token: 0,
        expires_at_ms: 0,
        next_token: 1,
    }

    ## True when the lease has an active, non-expired holder at monotonic timestamp `now_ms`.
    is_active : State, U64 -> Bool
    is_active = |state, now_ms| {
        !Str.is_empty(state.holder) and now_ms < state.expires_at_ms
    }

    ## True when no holder is active at `now_ms` (either vacant or expired).
    is_expired : State, U64 -> Bool
    is_expired = |state, now_ms| !is_active(state, now_ms)

    ## Remaining lease duration in milliseconds at `now_ms` (`0` when vacant or expired).
    remaining_ms : State, U64 -> U64
    remaining_ms = |state, now_ms| {
        if is_active(state, now_ms) { state.expires_at_ms - now_ms } else { 0 }
    }

    ## Active holder ID at `now_ms`, or `Err(Vacant)`.
    holder_of : State, U64 -> Try(Str, [Vacant])
    holder_of = |state, now_ms| {
        if is_active(state, now_ms) { Ok(state.holder) } else { Err(Vacant) }
    }

    ## Current active fencing token at `now_ms`, or `Err(Vacant)`.
    fence_token : State, U64 -> Try(U64, [Vacant])
    fence_token = |state, now_ms| {
        if is_active(state, now_ms) { Ok(state.token) } else { Err(Vacant) }
    }

    ## Acquire the lease for `holder` with duration `ttl_ms` at `now_ms`.
    ## Succeeds when vacant or expired, issuing a strictly greater fencing token.
    acquire : State, Str, U64, U64 -> Try(State, [EmptyHolder, InvalidTtl, AlreadyHeld, Exhausted])
    acquire = |state, raw_holder, now_ms, ttl_ms| {
        holder = Str.trim(raw_holder)
        if Str.is_empty(holder) {
            Err(EmptyHolder)
        } else if ttl_ms == 0 {
            Err(InvalidTtl)
        } else if is_active(state, now_ms) {
            Err(AlreadyHeld)
        } else if state.next_token == 0 {
            Err(Exhausted)
        } else {
            issued = state.next_token
            next_tok = if issued == u64_max { 0 } else { issued + 1 }
            expiry = add_sat(now_ms, ttl_ms)
            Ok({
                holder,
                token: issued,
                expires_at_ms: expiry,
                next_token: next_tok,
            })
        }
    }

    ## Renew an active lease held by `holder` presenting the matching fencing `token`.
    renew : State, Str, U64, U64, U64 -> Try(State, [InvalidTtl, Expired, NotOwner, StaleToken])
    renew = |state, raw_holder, token, now_ms, ttl_ms| {
        holder = Str.trim(raw_holder)
        if ttl_ms == 0 {
            Err(InvalidTtl)
        } else if !is_active(state, now_ms) {
            Err(Expired)
        } else if state.holder != holder {
            Err(NotOwner)
        } else if state.token != token {
            Err(StaleToken)
        } else {
            Ok({
                holder: state.holder,
                token: state.token,
                expires_at_ms: add_sat(now_ms, ttl_ms),
                next_token: state.next_token,
            })
        }
    }

    ## Voluntarily release an active lease held by `holder` with matching `token`.
    release : State, Str, U64, U64 -> Try(State, [Expired, NotOwner, StaleToken])
    release = |state, raw_holder, token, now_ms| {
        holder = Str.trim(raw_holder)
        if !is_active(state, now_ms) {
            Err(Expired)
        } else if state.holder != holder {
            Err(NotOwner)
        } else if state.token != token {
            Err(StaleToken)
        } else {
            Ok({
                holder: "",
                token: 0,
                expires_at_ms: 0,
                next_token: state.next_token,
            })
        }
    }

    add_sat : U64, U64 -> U64
    add_sat = |a, b| if a > u64_max - b { u64_max } else { a + b }
}

expect Lease.is_expired(Lease.vacant, 0) == Bool.True
expect Lease.remaining_ms(Lease.vacant, 100) == 0
expect Lease.holder_of(Lease.vacant, 100) == Err(Vacant)
expect Lease.acquire(Lease.vacant, "   ", 100, 500) == Err(EmptyHolder)
expect Lease.acquire(Lease.vacant, "node-a", 100, 0) == Err(InvalidTtl)
expect {
    match Lease.acquire(Lease.vacant, "node-a", 1000, 500) {
        Err(_) => Bool.False
        Ok(s1) => {
            blocked = Lease.acquire(s1, "node-b", 1200, 500)
            wrong_owner = Lease.renew(s1, "node-b", 1, 1200, 500)
            stale_tok = Lease.renew(s1, "node-a", 99, 1200, 500)
            match Lease.renew(s1, "node-a", 1, 1400, 600) {
                Err(_) => Bool.False
                Ok(s2) => {
                    match Lease.acquire(s2, "node-b", 2000, 500) {
                        Err(_) => Bool.False
                        Ok(s3) => {
                            match Lease.release(s3, "node-b", 2, 2100) {
                                Err(_) => Bool.False
                                Ok(s4) => {
                                    Lease.holder_of(s1, 1200) == Ok("node-a")
                                        and Lease.fence_token(s1, 1200) == Ok(1)
                                        and Lease.remaining_ms(s1, 1200) == 300
                                        and blocked == Err(AlreadyHeld)
                                        and wrong_owner == Err(NotOwner)
                                        and stale_tok == Err(StaleToken)
                                        and Lease.remaining_ms(s2, 1500) == 500
                                        and Lease.fence_token(s3, 2100) == Ok(2)
                                        and Lease.is_expired(s4, 2100) == Bool.True
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
