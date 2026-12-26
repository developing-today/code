## Pure deterministic graceful-shutdown and drain-gate state machine portable across CLI, desktop, web, Android, and cloud Roc hosts.
## Tracks bounded in-flight work, rejects new admissions once draining begins, and signals completion when in-flight count hits zero.
DrainGate := {}.{
    DrainGate : {
        max_in_flight : U64,
        in_flight : U64,
        draining : Bool,
    }

    ## Create an open drain gate with positive concurrency capacity (`max_in_flight > 0`).
    init : U64 -> Try(DrainGate, [InvalidCapacity])
    init = |max_in_flight| {
        if max_in_flight == 0 {
            Err(InvalidCapacity)
        } else {
            Ok({
                max_in_flight: max_in_flight,
                in_flight: 0,
                draining: Bool.False,
            })
        }
    }

    ## Number of currently admitted in-flight operations.
    in_flight : DrainGate -> U64
    in_flight = |gate| gate.in_flight

    ## True once graceful drain has been initiated.
    is_draining : DrainGate -> Bool
    is_draining = |gate| gate.draining

    ## True when draining has been initiated and all in-flight operations have finished.
    is_drained : DrainGate -> Bool
    is_drained = |gate| gate.draining and gate.in_flight == 0

    ## Remaining admission slots while open (`0` once draining or at capacity).
    remaining_capacity : DrainGate -> U64
    remaining_capacity = |gate| {
        if gate.draining or gate.in_flight >= gate.max_in_flight {
            0
        } else {
            gate.max_in_flight - gate.in_flight
        }
    }

    ## Transition the gate into draining mode so no further work is admitted.
    begin_drain : DrainGate -> DrainGate
    begin_drain = |gate| {
        max_in_flight: gate.max_in_flight,
        in_flight: gate.in_flight,
        draining: Bool.True,
    }

    ## Admit one unit of work if open and below `max_in_flight`.
    try_enter : DrainGate -> Try(DrainGate, [Draining, AtCapacity])
    try_enter = |gate| {
        if gate.draining {
            Err(Draining)
        } else if gate.in_flight >= gate.max_in_flight {
            Err(AtCapacity)
        } else {
            Ok({
                max_in_flight: gate.max_in_flight,
                in_flight: gate.in_flight + 1,
                draining: gate.draining,
            })
        }
    }

    ## Release one completed unit of work without underflow.
    leave : DrainGate -> Try(DrainGate, [NoInFlight])
    leave = |gate| {
        if gate.in_flight == 0 {
            Err(NoInFlight)
        } else {
            Ok({
                max_in_flight: gate.max_in_flight,
                in_flight: gate.in_flight - 1,
                draining: gate.draining,
            })
        }
    }
}

expect DrainGate.init(0) == Err(InvalidCapacity)
expect {
    match DrainGate.init(2) {
        Ok(g0) => {
            match DrainGate.try_enter(g0) {
                Ok(g1) => {
                    match DrainGate.try_enter(g1) {
                        Ok(g2) => {
                            d2 = DrainGate.begin_drain(g2)
                            match DrainGate.leave(d2) {
                                Ok(d1) => {
                                    match DrainGate.leave(d1) {
                                        Ok(d0) => {
                                            DrainGate.remaining_capacity(g0) == 2
                                                and DrainGate.try_enter(g2) == Err(AtCapacity)
                                                and DrainGate.try_enter(d2) == Err(Draining)
                                                and DrainGate.remaining_capacity(d2) == 0
                                                and DrainGate.is_draining(d1) == Bool.True
                                                and DrainGate.is_drained(d1) == Bool.False
                                                and DrainGate.is_drained(d0) == Bool.True
                                                and DrainGate.leave(d0) == Err(NoInFlight)
                                        }
                                        Err(_) => Bool.False
                                    }
                                }
                                Err(_) => Bool.False
                            }
                        }
                        Err(_) => Bool.False
                    }
                }
                Err(_) => Bool.False
            }
        }
        Err(_) => Bool.False
    }
}
