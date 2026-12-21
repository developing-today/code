# Research Supplement: SLOG (VLDB 2019) -- Serializable, Low-Latency, Geo-Replicated Transactions

- **Track / Cells**: Track A (`A343`-`A345`)
- **Batch**: `21513-b259`
- **Issue Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Additive docs-only research supplement (`compiled_by_producer: false`)

## 1. Executive Summary

SLOG (Kun Ren, Dennis Li, and Daniel J. Abadi, PVLDB 12(11):1747-1761, 2019) is a geo-replicated transactional database architecture that simultaneously achieves **(1) strict serializability**, **(2) low-latency reads and writes for geographically local (single-home) transactions**, and **(3) high throughput under contention**.

Whereas Spanner incurs cross-region consensus/2PC latency on writes and Calvin routes every transaction through a global Paxos sequencing layer before execution, SLOG exploits data-access locality by assigning each data granule a **home region** and combining per-region deterministic logs with a global deterministic ordering mechanism for multi-home transactions.

## 2. Architecture and Core Protocols

1. **Data Granules and Home-Region Mastering**:
   - Every data granule (a record or sorted range) carries metadata recording two values: its current **master (home) region identifier** and a **master-change counter** (combinable into a compact 8-bit header for deployments of up to 8 regions).
   - Each region maintains an asynchronously updated distributed index called the **Lookup Master** mapping granule IDs to home-region metadata. Because Lookup Master may serve stale metadata after remastering, transactions validate home-region metadata during deterministic execution and restart/re-route if a granule has moved.
2. **Single-Home vs. Multi-Home Transaction Paths**:
   - **Single-Home Transactions**: When all accessed granules are mastered in the client's local region, SLOG appends the transaction directly to that region's local log without any cross-region round trips. Reads and writes complete at intra-region latency while preserving strict serializability because all writes to a granule flow through its home region.
   - **Multi-Home Transactions**: When a transaction spans granules mastered in multiple regions, SLOG coordinates ordering across the involved home regions using a deterministic architecture that moves most cross-region communication outside the conflict/lock-holding boundary, sustaining high throughput even under contended workloads.
3. **Configurable Availability Levels**:
   - **Intra-Region Synchronous Replication**: Synchronous replication only within the home region (lowest latency; vulnerable to full-region outage).
   - **Nearby-Region / Multi-AZ Synchronous Replication**: Synchronous replication to one or more nearby regions or availability zones to survive entire-region failures while avoiding global WAN consensus on single-home writes.

## 3. Trade-Offs vs. Spanner and Calvin

| Dimension                  | Spanner                 | Calvin                             | SLOG                                                 |
| -------------------------- | ----------------------- | ---------------------------------- | ---------------------------------------------------- |
| Consistency                | Strict serializability  | Strict serializability             | Strict serializability                               |
| Local write latency        | Cross-region Paxos/2PC  | Global Paxos sequencing            | Intra-region (single-home fast path)                 |
| High-contention throughput | Reduced by 2PL over WAN | High (deterministic lock-free WAN) | High (deterministic ordering outside lock window)    |
| Locality assumption        | General                 | General                            | Best when workload exhibits regional access locality |

- **Empirical Takeaway**: In the PVLDB 2019 evaluation, SLOG reduced transaction latency by more than an order of magnitude compared to Spanner and Calvin on locality-rich workloads while retaining deterministic high throughput under contention.

## 4. Verification Commands (For Integrator / Landing Side)

- Confirm file presence and ASCII/Markdown cleanliness:
  - `git status --short`
  - `python3 -c "import pathlib; t=pathlib.Path('doc/20261216164501_research_supplement-slog-vldb2019-geo-replicated-transactions/README.md').read_text(); assert t.isascii()"`

## 5. Primary Sources

- Kun Ren, Dennis Li, Daniel J. Abadi, "SLOG: Serializable, Low-latency, Geo-replicated Transactions," PVLDB 12(11):1747-1761, 2019 (`https://www.vldb.org/pvldb/vol12/p1747-ren.pdf`)
- DOI record: `https://doi.org/10.14778/3342263.3342647`
- Semantic Scholar paper summary: `https://www.semanticscholar.org/paper/SLOG%3A-Serializable%2C-Low-latency%2C-Geo-replicated-Ren-Li/a746b6eef9364986ee6c0100d3fd07cc8077c533`
