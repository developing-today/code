## Pure bounded concurrency semaphore permit tracker portable across CLI, desktop, web, Android, and cloud hosts.
Semaphore := {}.{
    State := {
        capacity : U64,
        in_use : U64,
    }.{}

    ## Create a semaphore with `capacity > 0` available permits.
    init : U64 -> Try(State, [InvalidCapacity])
    init = |cap| {
        if cap == 0 {
            Err(InvalidCapacity)
        } else {
            Ok({ capacity: cap, in_use: 0 })
        }
    }

    ## Maximum configured permits.
    capacity : State -> U64
    capacity = |state| state.capacity

    ## Currently held permits.
    in_use : State -> U64
    in_use = |state| state.in_use

    ## Permits currently available to acquire (`0` when saturated or over-subscribed after a shrink).
    available : State -> U64
    available = |state| {
        if state.in_use >= state.capacity { 0 } else { state.capacity - state.in_use }
    }

    ## True when no additional permits can be acquired.
    is_saturated : State -> Bool
    is_saturated = |state| state.in_use >= state.capacity

    ## Acquire `n` permits (`n > 0`), returning `Err(Exhausted)` when fewer than `n` are available.
    acquire_n : State, U64 -> Try(State, [InvalidCount, Exhausted])
    acquire_n = |state, n| {
        if n == 0 {
            Err(InvalidCount)
        } else if n > available(state) {
            Err(Exhausted)
        } else {
            Ok({ capacity: state.capacity, in_use: state.in_use + n })
        }
    }

    ## Acquire a single permit.
    acquire : State -> Try(State, [Exhausted])
    acquire = |state| {
        match acquire_n(state, 1) {
            Ok(next) => Ok(next)
            Err(_) => Err(Exhausted)
        }
    }

    ## Release `n` permits (`n > 0`), rejecting releases exceeding `in_use`.
    release_n : State, U64 -> Try(State, [InvalidCount, OverRelease])
    release_n = |state, n| {
        if n == 0 {
            Err(InvalidCount)
        } else if n > state.in_use {
            Err(OverRelease)
        } else {
            Ok({ capacity: state.capacity, in_use: state.in_use - n })
        }
    }

    ## Release a single permit.
    release : State -> Try(State, [OverRelease])
    release = |state| {
        match release_n(state, 1) {
            Ok(next) => Ok(next)
            Err(_) => Err(OverRelease)
        }
    }

    ## Resize capacity (`new_cap > 0`). Existing `in_use` permits remain valid until released.
    resize : State, U64 -> Try(State, [InvalidCapacity])
    resize = |state, new_cap| {
        if new_cap == 0 {
            Err(InvalidCapacity)
        } else {
            Ok({ capacity: new_cap, in_use: state.in_use })
        }
    }

    ## Utilization in basis points (`0..10_000`), capped at `10_000` when over-subscribed after a shrink.
    utilization_bps : State -> U64
    utilization_bps = |state| {
        if state.capacity == 0 or state.in_use >= state.capacity {
            10_000
        } else {
            (state.in_use * 10_000) // state.capacity
        }
    }
}

expect Semaphore.init(0) == Err(InvalidCapacity)
expect {
    match Semaphore.init(4) {
        Ok(s0) => {
            match Semaphore.acquire_n(s0, 3) {
                Ok(s1) => Semaphore.available(s1) == 1 and Semaphore.utilization_bps(s1) == 7_500
                Err(_) => Bool.False
            }
        }
        Err(_) => Bool.False
    }
}
expect {
    match Semaphore.init(2) {
        Ok(s0) => {
            match Semaphore.acquire_n(s0, 2) {
                Ok(s1) => Semaphore.is_saturated(s1) and Semaphore.acquire(s1) == Err(Exhausted)
                Err(_) => Bool.False
            }
        }
        Err(_) => Bool.False
    }
}
expect {
    match Semaphore.init(4) {
        Ok(s0) => {
            match Semaphore.acquire_n(s0, 3) {
                Ok(s1) => {
                    match Semaphore.resize(s1, 2) {
                        Ok(s2) => Semaphore.available(s2) == 0 and Semaphore.utilization_bps(s2) == 10_000
                        Err(_) => Bool.False
                    }
                }
                Err(_) => Bool.False
            }
        }
        Err(_) => Bool.False
    }
}
expect {
    match Semaphore.init(2) {
        Ok(s0) => Semaphore.release(s0) == Err(OverRelease)
        Err(_) => Bool.False
    }
}
