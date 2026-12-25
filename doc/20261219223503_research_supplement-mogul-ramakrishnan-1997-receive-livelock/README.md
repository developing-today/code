# Research Supplement: Eliminating Receive Livelock in an Interrupt-Driven Kernel (Mogul & Ramakrishnan, 1997) (A550-A552)

- **Programme**: `developing-today/code` Spec-Gen Producer Programme (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Track / Cells**: Track A (`A550-A552`)
- **Primary Source**: J. C. Mogul and K. K. Ramakrishnan, "Eliminating Receive Livelock in an Interrupt-Driven Kernel", _ACM Transactions on Computer Systems (TOCS)_, Vol. 15, No. 3, pp. 217-252, 1997 ([Semantic Scholar](https://www.semanticscholar.org/paper/Eliminating-receive-livelock-in-an-interrupt-driven-Mogul-Ramakrishnan/7d15a31ef08255b5e4b38fb7034a6960cb7ecdc0))

## Overview

Mogul and Ramakrishnan analyze why BSD-derived interrupt-driven kernels collapse to zero useful throughput under high packet arrival rates -- a failure mode they name **receive livelock**. When NIC receive interrupts preempt lower-priority IP processing (`ipintrq` software interrupts), transmit completion, and user-space threads, the host spends 100% of CPU cycles accepting packets that are later dropped in full queues. Companion pathologies include burst-inflated first-packet latency and transmit starvation. Interrupt batching raises the Maximum Loss-Free Receive Rate (MLFRR) but only shifts the collapse cliff rather than eliminating it.

## Four-Part Architectural Fix

1. **Use Interrupts Only to Start Polling**:
   - The NIC interrupt handler records pending work, schedules a kernel polling thread, and leaves device interrupts disabled until the poller drains all pending packets.
   - Preserves low interrupt latency under light load while eliminating per-packet interrupt storms under saturation.
2. **Process Accepted Packets to Completion**:
   - The receive callback invokes IP processing directly (removing the intermediate `ipintrq` and its software interrupt). Each accepted packet advances to the output queue or socket before the next packet is dequeued; excess traffic drops cheaply at the NIC ring before consuming host CPU.
3. **Bound Work per Device and Round-Robin**:
   - Each device callback enforces a packet quota (10-20 packets on their DECstation 3000/300 testbed) before yielding to service other interfaces and transmit completion, preventing receive polling from starving outbound descriptor reclamation.
4. **Apply Downstream Backpressure and CPU Caps**:
   - Queue-occupancy feedback from downstream consumers (for example, halting intake when a `screend` queue hits 75% full until it drains to 25%, with a timeout safeguard) and per-10ms CPU caps ensure user-space processes continue making progress during floods.

## Relevance to `developing-today/code`

- **Overload Stability (`pkgs/id` Sync & Serving Limits)**: Throughput past saturation must remain flat rather than collapsing; rejecting excess frames at the ingress boundary avoids wasting CPU on partially processed work.
- **Bounded Quotas and Backpressure**: Pairing per-peer batch quotas with downstream queue-occupancy watermarks prevents ingress floods from starving outbound acknowledgments or control-plane tasks.

## References

- J. C. Mogul and K. K. Ramakrishnan, "Eliminating Receive Livelock in an Interrupt-Driven Kernel", ACM TOCS 15(3):217-252, 1997: https://www.semanticscholar.org/paper/Eliminating-receive-livelock-in-an-interrupt-driven-Mogul-Ramakrishnan/7d15a31ef08255b5e4b38fb7034a6960cb7ecdc0
