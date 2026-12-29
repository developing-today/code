# Research Supplement: Morris (1978) -- Counting Large Numbers of Events in Small Registers

- **Batch**: `21513-b642` (`offset-producer-seat`)
- **Track / Cells**: Track A (`A850-A852`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Robert Morris, _Counting Large Numbers of Events in Small Registers_, Communications of the ACM (CACM), Vol. 21, No. 10 (October 1978), pp. 840--842 (DOI: `10.1145/359619.359627`): https://www.semanticscholar.org/paper/Counting-large-numbers-of-events-in-small-registers-Morris/777df8324470704f0a2907e7db22e7b14218550f
  - NDLI / ACM Digital Library bibliographic record: https://ndl.iitkgp.ac.in/re_document/acm_dl/1234567_acm_magaz/9529

## Overview

Robert Morris's 1978 CACM paper introduced probabilistic approximate counting -- a foundational streaming algorithm that maintains an approximate count of `n` events using `O(log log n)` bits of state instead of the `O(log n)` bits required for an exact counter. Morris demonstrated that an 8-bit register (a single byte) can track as many as 130,000 events with a relative error that remains substantially independent of `n`.

## Core Algorithm and Estimation

- **State representation**: Store a small integer register `v` (initialized to `0`), representing an approximate logarithm of the event count.
- **Probabilistic update**: On each incoming event, increment `v` by `1` with probability `p(v) = 2^(-v)` (or, in Morris's generalized base `a > 1`, with probability proportional to `a^(-v)` so error variance can be tuned against maximum representable range).
- **Unbiased estimator**: For the base-2 variant, the estimated count is `n_hat = 2^v - 1`, which satisfies `E[2^v - 1] = n` by induction over increments.
- **Space-accuracy trade-off**: Because the counter grows logarithmically with `n`, register width scales as `O(log log n)`. Averaging `k` independent Morris counters (or choosing a base `a` closer to `1`) shrinks standard relative error at the cost of extra bits per counter.

## Historical Impact on Streaming Algorithms

Morris (1978) laid the groundwork for subsequent single-pass probabilistic sketches including Flajolet-Martin probabilistic counting (1983/1985), LogLog (2003), and HyperLogLog, as well as compact hardware performance counters and LFU cache frequency estimators (such as Redis's 8-bit logarithmic LFU counter).

## Applicability to `developing-today/code`

When specifying compact telemetry histograms, bounded-memory frequency sketches, or LFU eviction counters in `developing-today/code`, cite Morris (1978) for the `O(log log n)` register sizing and base-tuning trade-offs between dynamic range and relative error.
