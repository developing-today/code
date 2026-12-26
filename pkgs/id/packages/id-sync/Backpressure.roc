## Pure deterministic high-water / low-water hysteresis backpressure controller portable across all Roc hosts.
## Prevents producer/consumer oscillation on sync outboxes and replication queues using integer capacity accounting.
Backpressure := {}.{
    State : {
        low_water : U64,
        high_water : U64,
        capacity : U64,
        queued : U64,
        paused : Bool,
    }

    ## Create a backpressure controller with `0 < low_water <= high_water <= capacity`.
    init : U64, U64, U64 -> Try(State, [InvalidWatermarks])
    init = |low_water, high_water, capacity| {
        if low_water == 0 or low_water > high_water or high_water > capacity {
            Err(InvalidWatermarks)
        } else {
            Ok({
                low_water: low_water,
                high_water: high_water,
                capacity: capacity,
                queued: 0,
                paused: Bool.False,
            })
        }
    }

    ## True when producers should pause until the queue drains to `low_water`.
    is_paused : State -> Bool
    is_paused = |state| state.paused

    ## Remaining headroom before hitting `capacity`.
    remaining_capacity : State -> U64
    remaining_capacity = |state| {
        if state.queued >= state.capacity { 0 } else { state.capacity - state.queued }
    }

    ## Enqueue `count` items if they fit in `capacity`; engages `paused` once `queued >= high_water`.
    enqueue : State, U64 -> Try(State, [QueueFull])
    enqueue = |state, count| {
        if count > remaining_capacity(state) {
            Err(QueueFull)
        } else {
            next_queued = state.queued + count
            next_paused = state.paused or next_queued >= state.high_water
            Ok({
                low_water: state.low_water,
                high_water: state.high_water,
                capacity: state.capacity,
                queued: next_queued,
                paused: next_paused,
            })
        }
    }

    ## Drain up to `count` items (saturating at 0); releases `paused` once `queued <= low_water`.
    drain : State, U64 -> State
    drain = |state, count| {
        next_queued = if count >= state.queued { 0 } else { state.queued - count }
        next_paused = if next_queued <= state.low_water { Bool.False } else { state.paused }
        {
            low_water: state.low_water,
            high_water: state.high_water,
            capacity: state.capacity,
            queued: next_queued,
            paused: next_paused,
        }
    }

    ## Queue fill ratio in integer basis points (`0..10_000`).
    fill_bps : State -> U64
    fill_bps = |state| {
        if state.capacity == 0 {
            10_000
        } else {
            (state.queued * 10_000) // state.capacity
        }
    }

    ## Clear queued items and resume producers.
    reset : State -> State
    reset = |state| {
        {
            low_water: state.low_water,
            high_water: state.high_water,
            capacity: state.capacity,
            queued: 0,
            paused: Bool.False,
        }
    }
}

expect Backpressure.init(0, 80, 100) == Err(InvalidWatermarks)
expect Backpressure.init(90, 80, 100) == Err(InvalidWatermarks)
expect Backpressure.init(50, 110, 100) == Err(InvalidWatermarks)
expect {
    match Backpressure.init(40, 80, 100) {
        Ok(s0) => {
            match Backpressure.enqueue(s0, 80) {
                Ok(s1) => {
                    s2 = Backpressure.drain(s1, 30)
                    s3 = Backpressure.drain(s2, 10)
                    Backpressure.is_paused(s1) == Bool.True
                        and Backpressure.is_paused(s2) == Bool.True
                        and s2.queued == 50
                        and Backpressure.is_paused(s3) == Bool.False
                        and s3.queued == 40
                        and Backpressure.fill_bps(s3) == 4_000
                }
                Err(_) => Bool.False
            }
        }
        Err(_) => Bool.False
    }
}
expect {
    match Backpressure.init(40, 80, 100) {
        Ok(s0) => Backpressure.enqueue(s0, 101) == Err(QueueFull)
        Err(_) => Bool.False
    }
}
