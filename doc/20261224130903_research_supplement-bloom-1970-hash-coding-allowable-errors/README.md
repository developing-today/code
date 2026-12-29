# Research Supplement: Burton H. Bloom (1970) -- Space/Time Trade-offs in Hash Coding with Allowable Errors

- **Track / Cells**: Track A (`A838-A840`)
- **Batch**: `21513-b633` (`code-producer-seat`)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: https://www.semanticscholar.org/paper/Space-time-trade-offs-in-hash-coding-with-allowable-Bloom/f39a2c11983b21fd5054d5393614959bfbc4e50f
- **Publication**: Communications of the ACM, Vol. 13, No. 7, July 1970, pp. 422-426 (DOI: `10.1145/362686.362692`)

## Overview

Burton H. Bloom's 1970 CACM paper analyzes the trade-off between hash area size (space), average rejection time (time), and an allowable false-positive fraction when testing a stream of messages one-by-one for membership in a fixed set $M$. It introduces two space-saving hash-coding methods, the second of which became known as the **Bloom filter**.

## Core Construction (Method 2 -- Bit Array)

- A hash area of $N$ bits is initialized to all `0`s.
- To insert each message in set $M$, the message is hashed into $d$ distinct bit addresses $a_1, a_2, \dots, a_d$, and all $d$ corresponding bits are set to `1`.
- To test a query message, the same $d$ bit addresses are generated and inspected sequentially:
  - If any inspected bit is `0`, the message is definitely not in $M$ (zero false negatives) and is rejected immediately.
  - If all $d$ bits are `1`, the message is accepted as a member, with a small probability of false positive error.

## Analytical Trade-Offs

- Bloom defines the allowable error fraction as $P = (n_a - n) / (n_t - n)$, where $n$ is the set size, $n_a$ is the number of accepted messages in the message space, and $n_t$ is the total number of distinct messages.
- Increasing the number of hash probes $d$ initially lowers false positives, but beyond the point where half the bits in the hash field are `1` and half are `0`, adding another probe increases the density of `1` bits enough to worsen expected performance.
- Allowing a small false-positive rate yields a substantially smaller hash area than conventional cell-based hash coding without increasing average rejection time.
