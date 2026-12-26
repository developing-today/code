## Pure deterministic sliding sequence delivery window for ordered replication frames across CLI, desktop, web, Android, and cloud Roc hosts.
## Classifies incoming sequence numbers relative to the next expected sequence and bounded lookahead window.
DeliveryWindow := {}.{
    DeliveryWindow : {
        next_expected : U64,
        window_size : U64,
        delivered_count : U64,
    }

    Disposition : [AlreadyDelivered, InOrder, BufferedFuture, BeyondWindow]

    ## Initialize a delivery window starting at `start_seq` with positive `window_size`.
    init : U64, U64 -> Try(DeliveryWindow, [InvalidWindowSize])
    init = |start_seq, window_size| {
        if window_size == 0 {
            Err(InvalidWindowSize)
        } else {
            Ok({
                next_expected: start_seq,
                window_size: window_size,
                delivered_count: 0,
            })
        }
    }

    ## Next contiguous sequence number expected for immediate delivery.
    next_expected : DeliveryWindow -> U64
    next_expected = |win| win.next_expected

    ## Configured lookahead window width.
    window_size : DeliveryWindow -> U64
    window_size = |win| win.window_size

    ## Total number of frames advanced in-order through this window.
    delivered_count : DeliveryWindow -> U64
    delivered_count = |win| win.delivered_count

    ## Exclusive upper sequence bound accepted into the lookahead window.
    max_acceptable : DeliveryWindow -> U64
    max_acceptable = |win| win.next_expected + win.window_size

    ## Classify an incoming sequence number against the current window bounds.
    classify : DeliveryWindow, U64 -> Disposition
    classify = |win, seq| {
        if seq < win.next_expected {
            AlreadyDelivered
        } else if seq == win.next_expected {
            InOrder
        } else if seq < max_acceptable(win) {
            BufferedFuture
        } else {
            BeyondWindow
        }
    }

    ## Advance the window by one frame when `seq == next_expected`.
    advance_in_order : DeliveryWindow, U64 -> Try(DeliveryWindow, [OutOfOrder])
    advance_in_order = |win, seq| {
        if seq != win.next_expected {
            Err(OutOfOrder)
        } else {
            Ok({
                next_expected: win.next_expected + 1,
                window_size: win.window_size,
                delivered_count: win.delivered_count + 1,
            })
        }
    }
}

expect DeliveryWindow.init(1, 0) == Err(InvalidWindowSize)
expect {
    match DeliveryWindow.init(10, 4) {
        Ok(w0) => {
            match DeliveryWindow.advance_in_order(w0, 10) {
                Ok(w1) => {
                    DeliveryWindow.max_acceptable(w0) == 14
                        and DeliveryWindow.classify(w0, 9) == AlreadyDelivered
                        and DeliveryWindow.classify(w0, 10) == InOrder
                        and DeliveryWindow.classify(w0, 13) == BufferedFuture
                        and DeliveryWindow.classify(w0, 14) == BeyondWindow
                        and DeliveryWindow.advance_in_order(w0, 11) == Err(OutOfOrder)
                        and DeliveryWindow.next_expected(w1) == 11
                        and DeliveryWindow.delivered_count(w1) == 1
                        and DeliveryWindow.window_size(w1) == 4
                        and DeliveryWindow.classify(w1, 10) == AlreadyDelivered
                        and DeliveryWindow.classify(w1, 14) == BufferedFuture
                }
                Err(_) => Bool.False
            }
        }
        Err(_) => Bool.False
    }
}
