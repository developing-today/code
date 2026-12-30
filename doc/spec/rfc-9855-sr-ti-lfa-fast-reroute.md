# RFC 9855: Topology Independent Fast Reroute Using Segment Routing (TI-LFA)

- **RFC**: [RFC 9855](https://www.rfc-editor.org/info/rfc9855/)
- **Status**: Proposed Standard
- **Published**: October 2025
- **Working Group / Area**: RTGWG (Routing Area Working Group) / RTG
- **Authors**: A. Bashandy, S. Litkowski, C. Filsfils, P. Francois, B. Decraene, D. Voyer
- **Tracking**: Refs #21513, Refs #18437, Refs #20785 (Track D, D940-D942)

## 1. Overview and Guarantees

Topology Independent Loop-Free Alternate (TI-LFA) provides local Fast Reroute
(FRR) at the Point of Local Repair (PLR) using Segment Routing (SR-MPLS and
SRv6). Across any two-connected link-state IGP topology, TI-LFA guarantees
loop-free backup paths that follow the expected post-convergence path
(`PCPath`) for:

- Single link failure
- Single node failure
- Single local Shared Risk Link Group (SRLG) failure

TI-LFA requires zero targeted LDP (T-LDP) sessions and zero additional network
signaling state beyond standard Segment Routing IGP advertisements. RFC 9855
requires no IANA actions (Section 11).

## 2. Repair List (RL) Construction (Sections 3-5)

For a protected resource `X` and destination `D`, the PLR `S` pre-computes the
post-convergence shortest-path tree `SPT_new(R, X)` and intersects:

- Extended P-space `P'(S, X)` (nodes reachable from `S` without traversing `X`)
- Q-space `Q(D, X)` (nodes that can reach `D` without traversing `X`)
- Expected post-convergence path `PCPath`

The general repair list takes the form `(Node-SID(P), EP(P, Q))` where `EP` is
an explicit segment path from `P` to `Q`, reducing cleanly by topology:

| Case                | SID Count | Mechanism                                           |
| ------------------- | --------- | --------------------------------------------------- |
| Direct LFA          | 0 SIDs    | Next-hop neighbor already in `Q(D, X)`              |
| Remote LFA (RLFA)   | 1 SID     | Single PQ node (`P == Q`)                           |
| Directed LFA (DLFA) | 2 SIDs    | Adjacent `P` and `Q`: `(Node-SID(P), Adj-SID(P-Q))` |
| General TI-LFA      | >= 2 SIDs | Multi-SID explicit path `EP(P, Q)` along `PCPath`   |

## 3. Active Segment Operations (Sections 6-7)

### 3.1 Segment Stack Manipulation Rules

- **Active Node Segment**: Kept unchanged beneath the pushed repair list `RL`.
- **Active Adjacency Followed by Adjacency `[Adj(S-F), Adj(F-M)]`**: Execute
  `NEXT` and `PUSH [RL(F), node(F)]` (or `RL(F)` alone if terminating on `F`).
- **Active Adjacency Followed by Node `[Adj(S-F), Node(T)]`**: Execute `NEXT`
  and `PUSH RL(Q)`.

### 3.2 Data-Plane Specifics (SR-MPLS vs. SRv6)

- **SR-MPLS**: If Penultimate Hop Popping (PHP) applies and `RL` ends at the
  penultimate node, pop the active node segment; otherwise pop and re-push the
  active node segment translated into `Q`'s Segment Routing Global Block (SRGB)
  label space before pushing `RL`.
- **SRv6**: Globally routed Adj-SIDs can shorten repair lists. Head-end
  encapsulation versus transit insertion follows RFC 8986 Section 5.

## 4. Flexible Algorithms and Operational Findings (Sections 8-9, Appendix B)

- **Flex-Algo Integration (RFC 9350)**: Compute P-space, Q-space, and `PCPath`
  using the constrained SPF of the target Flexible Algorithm. Construct `RL`
  exclusively from Flex-Algo SIDs or **unprotected** regular Adj-SIDs (using
  unprotected Adj-SIDs prevents double FRR activation).
- **Micro-Loop Avoidance**: Transient micro-loops during early PLR release are
  mitigated using local convergence delay timers (RFC 8333).
- **Real-Network Coverage Benchmarks (Appendix B)**: Evaluated across 9
  production topologies (`T1-T9`, spanning 34 to 587 nodes):
  - `<= 1` repair SID achieves **>99%** link and SRLG protection coverage
    (98.2%-100%).
  - `<= 2` repair SIDs achieves **>99%** node protection coverage
    (99.7%-100%).
