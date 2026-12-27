import sync.Backpressure
import sync.CreditFlow

SyncFlow2009z := {}.{}

# Backpressure: watermark validation, high-water pause hysteresis, low-water release, fill_bps, and reset.
expect match (
    Backpressure.init(0, 4, 8),
    Backpressure.init(5, 4, 8),
    Backpressure.init(2, 9, 8),
) {
    (Err(InvalidWatermarks), Err(InvalidWatermarks), Err(InvalidWatermarks)) => Bool.True
    _ => Bool.False
}

expect match Backpressure.init(2, 6, 8) {
    Ok(s0) => match Backpressure.enqueue(s0, 5) {
        Ok(s1) => match Backpressure.enqueue(s1, 1) {
            Ok(s2) => {
                overflow = Backpressure.enqueue(s2, 3)
                s3 = Backpressure.drain(s2, 3)
                s4 = Backpressure.drain(s3, 1)
                s5 = Backpressure.reset(s2)
                !Backpressure.is_paused(s1)
                    and Backpressure.is_paused(s2)
                    and Backpressure.remaining_capacity(s2) == 2
                    and Backpressure.fill_bps(s2) == 7500
                    and overflow == Err(QueueFull)
                    and Backpressure.is_paused(s3)
                    and s3.queued == 3
                    and !Backpressure.is_paused(s4)
                    and s4.queued == 2
                    and !Backpressure.is_paused(s5)
                    and s5.queued == 0
            }
            Err(_) => Bool.False
        }
        Err(_) => Bool.False
    }
    Err(_) => Bool.False
}

# CreditFlow: cap validation, initial clamping, consume/insufficient guard, saturating replenish, and reset.
expect CreditFlow.init(0, 0) == Err(InvalidCap)

expect match CreditFlow.init(10, 25) {
    Ok(f0) => match CreditFlow.consume(f0, 7) {
        Ok(f1) => {
            too_much = CreditFlow.consume(f1, 4)
            f2 = CreditFlow.replenish(f1, 5)
            f3 = CreditFlow.replenish(f2, 50)
            f4 = CreditFlow.reset(f1)
            CreditFlow.max_credits(f0) == 10
                and CreditFlow.available(f0) == 10
                and CreditFlow.in_flight(f0) == 0
                and CreditFlow.available(f1) == 3
                and CreditFlow.in_flight(f1) == 7
                and !CreditFlow.can_send(f1, 4)
                and CreditFlow.can_send(f1, 3)
                and too_much == Err(InsufficientCredits)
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
