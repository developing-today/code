# Spec: VirtualLog/Loglet sealing and MetaStore chain-refresh invariants

Follow-up to the research supplement in this directory; closes
developing-today/code#27155 (batch `21513-b286` Track A).
Refs #21513, #18437, #20785.

This note states the Delos virtual-consensus protocol (OSDI 2020) as
checkable invariants, so a replicated-log design in this repo can be
verified against them independently of the upper-layer state machine.
Terminology follows the supplement: a `VirtualLog` is the shared-log
API applications see; internally it is a chain of `Loglet`s, each an
independent consensus-backed log segment covering a disjoint range of
the virtual address space; a lightweight `MetaStore` holds the chain.

## 1. Chain structure invariants

- **C1 (partition).** The chain is an ordered list of Loglets whose
  ranges partition the virtual address space: ranges are disjoint,
  contiguous, and ordered; every position belongs to exactly one
  Loglet. Only the last Loglet's range is open-ended.
- **C2 (append-only chain).** Chain updates only append a new Loglet
  at the tail (via `reconfigExtend`, section 4) and close the
  previous tail's range. Existing entries are never removed,
  reordered, or re-ranged. A reader holding any historical chain
  version therefore maps every position it covers to the same Loglet
  as the current chain does.
- **C3 (single writer segment).** At most one Loglet -- the tail -- is
  unsealed and accepting appends at any time. All non-tail Loglets
  are sealed.

## 2. Sealing invariants

- **S1 (seal is terminal and monotonic).** Once a Loglet is sealed it
  never accepts another append and never unseals. Sealing fixes the
  Loglet's final tail position.
- **S2 (seal response bit).** Every Loglet operation response carries,
  alongside its result (for reads/appends, the tail position), a bit
  stating whether the Loglet is sealed. The bit is part of the
  consensus-backed response, not a side channel: a client that
  receives `sealed = true` may rely on S1 for that Loglet without
  further coordination.
- **S3 (no append across the seal).** An append racing a seal either
  lands before the seal point (and is inside the sealed range, hence
  readable forever via C2) or is rejected/redirected with
  `sealed = true`. There is no outcome where an append is
  acknowledged but lands outside the sealed range.
- **S4 (seal before extend).** `reconfigExtend` may append a successor
  only after the current tail is sealed (or sealing is part of the
  same transition, section 4). Two unsealed tails would violate C3
  and split the append order.

## 3. Stale-chain detection and MetaStore refresh

- **M1 (staleness is detectable locally).** A client with a cached
  chain detects staleness from the seal bit alone: `sealed = true`
  from the Loglet it believed was the tail proves its chain is behind
  the MetaStore's. No polling of the MetaStore is required for
  correctness, only for latency.
- **M2 (refresh is monotonic).** A chain fetched from the MetaStore is
  always a prefix-extension of any chain the client has seen before
  (by C2). Refresh therefore never invalidates positions already read
  or appends already acknowledged; the client retries the pending
  operation against the new tail.
- **M3 (MetaStore is not on the data path).** Reads and appends go
  directly to Loglets; the MetaStore is consulted only on chain
  refresh (M1) and on `reconfigExtend`. MetaStore unavailability
  blocks reconfiguration and stale-client recovery, but not
  steady-state operation against an unsealed tail.
- **M4 (refresh termination).** Each refresh strictly extends the
  client's chain (or confirms it current). A client that keeps
  receiving `sealed = true` after refreshing is racing repeated
  reconfigurations; bounded retry with backoff is a liveness policy,
  not a safety requirement.

## 4. `reconfigExtend` transitions

`reconfigExtend` is the only chain mutation. Its transition, from
chain `[..., L]` with `L` the tail:

1. **Seal** `L`, fixing its final position `p` (S1, S4). Appends
   racing this step resolve per S3.
2. **Append** successor Loglet `L'` covering `[p, infinity)` and
   publish chain `[..., L, L']` to the MetaStore atomically -- a
   reader sees either the old chain or the new one, never a chain
   whose tail range is closed with no successor (which would make
   positions `>= p` unaddressable) and never two open tails (C3).
3. Clients discover the transition lazily via the seal bit (M1) and
   refresh (M2); no client coordination or quiescence is required.

Triggers for `reconfigExtend` (failure of the tail's consensus group,
protocol upgrade, scaling change) are policy; the transition above is
the mechanism, and it is identical for all triggers. That uniformity
is what makes consensus protocols hot-swappable: `L'` may run a
different protocol, membership, or storage layout than `L`, because
the only contract crossing the boundary is C1-C3, S1-S4, and the
shared-log API.

## 5. Verification obligations

A design claiming Delos-style virtualization in this repo must state,
per invariant, how it is discharged -- proof, model check, or test --
without appealing to upper-layer state-machine behaviour:

- C1/C2: chain representation makes overlap/gap/reorder
  unrepresentable, or a checker validates every published chain.
- S2/S3: a test or model in which appends race a seal and every
  acknowledged append is readable from the sealed range afterwards.
- M1/M2: a stale client (chain cached before an extend) completes its
  pending append exactly once after refresh -- no duplicate append at
  the seam position `p`, no lost acknowledgement.
- Section 4 step 2: crash during extend leaves the MetaStore chain at
  either the old or the new version, and recovery does not require
  unsealing `L`.

Sparse vs. contiguous Loglet address spaces (leader-electing Loglets
may expose sparse positions) do not relax any invariant above; they
change only how positions inside one Loglet's range are assigned.

## Sources

- Balakrishnan et al., "Virtual Consensus in Delos", OSDI 2020:
  https://www.usenix.org/conference/osdi20/presentation/balakrishnan
- Supplement in this directory (`README.md`), batch `21513-b286`
  Track A.
