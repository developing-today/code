## Pure deterministic credit-based flow-control window portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Bounds outbound sync frames or batches by explicit peer credits with saturating replenishment and underflow-free in-flight tracking.
CreditFlow := {}.{
    State : {
        max_credits : U64,
        available : U64,
        in_flight : U64,
    }

    ## Initialize a flow-control window with `max_credits > 0`, clamping `initial_credits` to `max_credits`.
    init : U64, U64 -> Try(State, [InvalidCap])
    init = |max_credits, initial_credits| {
        if max_credits == 0 {
            Err(InvalidCap)
        } else {
            clamped = if initial_credits > max_credits { max_credits } else { initial_credits }
            Ok({
                max_credits: max_credits,
                available: clamped,
                in_flight: 0,
            })
        }
    }

    ## Currently available send credits.
    available : State -> U64
    available = |flow| flow.available

    ## Configured maximum credit ceiling.
    max_credits : State -> U64
    max_credits = |flow| flow.max_credits

    ## Credits currently consumed by unacknowledged in-flight work.
    in_flight : State -> U64
    in_flight = |flow| flow.in_flight

    ## True when `cost` credits can be consumed immediately.
    can_send : State, U64 -> Bool
    can_send = |flow, cost| cost <= flow.available

    ## Consume `cost` credits for an outbound batch, or `Err(InsufficientCredits)`.
    consume : State, U64 -> Try(State, [InsufficientCredits])
    consume = |flow, cost| {
        if cost > flow.available {
            Err(InsufficientCredits)
        } else {
            Ok({
                max_credits: flow.max_credits,
                available: flow.available - cost,
                in_flight: flow.in_flight + cost,
            })
        }
    }

    ## Replenish `grant` credits from a peer acknowledgement, capping `available` at `max_credits` and saturating `in_flight` at `0`.
    replenish : State, U64 -> State
    replenish = |flow, grant| {
        sum = flow.available + grant
        next_available = if sum > flow.max_credits { flow.max_credits } else { sum }
        next_in_flight = if grant >= flow.in_flight { 0 } else { flow.in_flight - grant }
        {
            max_credits: flow.max_credits,
            available: next_available,
            in_flight: next_in_flight,
        }
    }

    ## Reset window to full `max_credits` available and zero `in_flight`.
    reset : State -> State
    reset = |flow| {
        max_credits: flow.max_credits,
        available: flow.max_credits,
        in_flight: 0,
    }
}

expect CreditFlow.init(0, 4) == Err(InvalidCap)
expect {
    match CreditFlow.init(10, 25) {
        Ok(f0) =>
            match CreditFlow.consume(f0, 6) {
                Ok(f1) => {
                    f2 = CreditFlow.replenish(f1, 4)
                    f3 = CreditFlow.replenish(f2, 50)
                    f4 = CreditFlow.reset(f1)
                    CreditFlow.available(f0) == 10
                        and CreditFlow.max_credits(f0) == 10
                        and CreditFlow.can_send(f1, 4) == Bool.True
                        and CreditFlow.can_send(f1, 5) == Bool.False
                        and CreditFlow.consume(f1, 5) == Err(InsufficientCredits)
                        and CreditFlow.in_flight(f1) == 6
                        and CreditFlow.available(f2) == 8
                        and CreditFlow.in_flight(f2) == 2
                        and CreditFlow.available(f3) == 10
                        and CreditFlow.in_flight(f3) == 0
                        and CreditFlow.available(f4) == 10
                        and CreditFlow.in_flight(f4) == 0
                }
                Err(_) => Bool.False
            }
        Err(_) => Bool.False
    }
}
