# Per-leg control queue bound (#20376)

The control path currently admits unlimited non-DATA frames, including mapped stream-0 frames. Bound each Scheduler (and thus each LiveLeg) to 256 queued controls and 1 MiB of aggregate header-plus-payload bytes. Both bounds apply independently of DATA credit. Count limits bound metadata for tiny frames; byte limits also reject oversized directly constructed public Frames without changing the codec.

Admission checks both limits before mutation. Overflow returns a protocol ERROR with the existing BrokerRefused reason and a control-queue-specific message; callers can refuse/close the offending leg. It never silently evicts controls or recursively queues the ERROR. No wire error-code change is required.

Accepted controls remain FIFO and preempt DATA. Capacity is released when pop_next removes a frame, not when an asynchronous transport write completes; an in-flight frame belongs to the caller, not the queue. Closing a stream still removes DATA only, leaving ordered controls accounted until dequeue.

Verified when: serve_proxy_route_slice tests observe explicit refusal at count and byte boundaries, FIFO and DATA priority, independent leg capacity, mapped stream-0 admission, and capacity reuse; the generated bounded-FIFO reference model agrees on every enqueue/dequeue. Existing codec and mux tests establish unchanged per-frame and DATA-credit contracts.
