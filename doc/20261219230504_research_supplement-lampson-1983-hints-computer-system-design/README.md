# Research Supplement: Hints for Computer System Design (Butler W. Lampson, 1983) (A553-A555)

- **Programme**: `developing-today/code` Spec-Gen Producer Programme (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Track / Cells**: Track A (`A553-A555`)
- **Primary Source**: Butler W. Lampson, "Hints for Computer System Design", _Proceedings of the Ninth ACM Symposium on Operating Systems Principles (SOSP)_, October 1983, pp. 33-48 ([Microsoft Research PDF](https://www.microsoft.com/en-us/research/wp-content/uploads/2016/02/acrobat-17.pdf))

## Overview

Lampson distills hard-won engineering lessons from Alto, Mesa, Star, Bravo, and early distributed systems into a structured taxonomy of design hints spanning **Functionality**, **Speed**, and **Fault Tolerance**. Unlike algorithm design -- where inputs and outputs are crisp -- computer system design confronts evolving requirements, deep internal interfaces, and the multiplicative cost of abstraction overhead (six layers each adding 50% overhead degrade top-level service by more than 10x).

## Core Principles

1. **Functionality and Interface Discipline**:
   - _Keep it simple; make it fast rather than general or powerful_: Do one thing well and leave composition to the client.
   - _Don't hide power_: Abstractions exist to conceal undesirable properties, not desirable performance or capabilities.
   - _Continuity and secrets_: Once a system exceeds ~250K lines of code, global change becomes intolerable unless modules are separated by interfaces kept stable for years ("keep secrets" of implementation).
   - _Handle normal and worst cases separately_: The normal case must be fast; the worst case must make some progress, even if that requires radically different strategies.
2. **Speed and Overload Control**:
   - _Use hints to speed up normal execution_: Unlike a cache, a hint may be wrong and is validated cheaply against the underlying truth.
   - _Split resources in a fixed way if in doubt_: Dedicated allocations are faster and more predictable than dynamic sharing.
   - _Safety first and shed load_: Avoid disaster rather than chasing theoretical optimum; shed load to control demand before demand exceeds roughly two-thirds of capacity on poorly characterized workloads.
   - _Batch and compute in background_: Batching reduces per-item overhead and simplifies error recovery.
3. **Fault Tolerance**:
   - _End-to-end error recovery_: Lower-layer checks are strictly performance optimizations; true reliability requires end-to-end verification.
   - _Log updates and make actions atomic or restartable_: Record the truth in an append-only log and design operations to be atomic or safely re-executable.

## Relevance to `developing-today/code`

- **Composable Small Crates (`pkgs/id`)**: Keeping core codecs and URI/varint primitives small, fast, and non-generalized avoids multiplicative abstraction tax across workspace layers.
- **Hints vs. Authoritative Truth**: Treating cached sync state or routing metadata as hints verified against cryptographic/canonical truth keeps hot paths fast without compromising correctness.
- **Separate Normal and Worst Cases**: Separating fast-path verification from bounded worst-case fallback/load-shedding paths aligns directly with serving-limit invariants.

## References

- Butler W. Lampson, "Hints for Computer System Design", Proc. 9th ACM SOSP, October 1983, pp. 33-48: https://www.microsoft.com/en-us/research/wp-content/uploads/2016/02/acrobat-17.pdf
