# Storage Quorum & LSN Watermark Reference

Reference for distributed-storage architecture reviews: failure-domain-aware
quorum sizing and the watermark rules that make single-replica reads safe.
The worked configuration throughout is the log-structured storage model used
by Amazon Aurora (Verbitski et al., "Amazon Aurora: Design Considerations for
High Throughput Cloud-Native Relational Databases", SIGMOD 2017): a volume is
split into segments, each segment is replicated **N = 6** times, placed
**2 replicas per availability zone (AZ) across 3 AZs**, and durability is
decided by quorum vote rather than by any single node.

Filed for developing-today/code#25122 (batch 21513-b117, Track A follow-up;
refs #21513, #18437, #20785).

## 1. Quorum sizes and intersection arithmetic

| Parameter | Value | Meaning                                                                    |
| --------- | ----- | -------------------------------------------------------------------------- |
| N         | 6     | replicas of each segment                                                   |
| Vw        | 4     | write quorum — a log record is durable only once stored on 4 of 6 replicas |
| Vr        | 3     | read quorum — recovery / segment reads consult 3 of 6 replicas             |

Quorums only work if any two quorums that must agree actually intersect.
Check the sums against N before anything else in a review:

- **Read/write intersection:** Vw + Vr = 4 + 3 = 7 > 6 = N.
  Any read quorum shares at least 7 − 6 = **1 replica** with every write
  quorum, so a recovery read always sees the latest durable write on at
  least one respondent.
- **Write/write intersection:** 2·Vw = 8 > 6 = N.
  Two write quorums share at least 8 − 6 = **2 replicas**, so two disjoint
  sets can never both declare different writes durable at the same LSN —
  no split-brain durability.
- **Why not Vw = 3?** 2·3 = 6 is _not_ > 6: two disjoint 3-node sets could
  each form a "write quorum" and diverge. A bare majority of nodes is not
  enough here because the quorum that matters is over _replicas of one
  segment_, and write/write intersection is the binding constraint.
- **Why not Vw = 5?** Write tolerance falls to N − Vw = 1 replica, and the
  loss of a single AZ (2 replicas, §2) would block all writes. Vw = 4 is
  the largest write quorum that still survives a full AZ loss.

## 2. Failure-domain arithmetic (the AZ is the unit, not the node)

Quorum counts must be evaluated against _failure domains_, because replicas
fail correlated by AZ (and by host/rack inside an AZ). With 2 replicas per
AZ over 3 AZs:

| Failure                        | Replicas left | Writes (need 4)                      | Quorum reads (need 3)                                                 |
| ------------------------------ | ------------- | ------------------------------------ | --------------------------------------------------------------------- |
| 1 replica                      | 5             | ✅ available                         | ✅ available                                                          |
| 2 replicas (incl. one full AZ) | 4             | ✅ available, zero further tolerance | ✅ available                                                          |
| 3 replicas                     | 3             | ❌ blocked                           | ✅ available (recovery reads still possible)                          |
| One AZ + 1 replica elsewhere   | 3             | ❌ blocked                           | ✅ available                                                          |
| 2 full AZs                     | 2             | ❌ blocked                           | ❌ blocked — data durable on disk but unavailable until an AZ returns |

Placement rules that make this table true — verify them in review, do not
assume them:

1. Segment replicas are anti-affine: exactly 2 per AZ, never 3+ of one
   segment in a single AZ, and no two replicas of a segment on one host.
2. A write is counted toward Vw only when the acknowledging replicas span
   the placement above; a quorum accidentally concentrated in one AZ
   (e.g. after rebalancing) silently voids the AZ-loss row of the table.
3. Writes tolerate N − Vw = **2** replica failures; quorum reads tolerate
   N − Vr = **3**. State both numbers, per segment, in every design doc —
   a volume is only as available as its worst-placed segment.

## 3. LSN watermarks: what "durable" means as a single number

Each segment's log is addressed by a log sequence number (LSN), monotone
within the volume. Three points matter:

- **Segment durable point** — the highest LSN such that every log record
  up to it is stored on a full write quorum (Vw = 4) of that segment's
  replicas.
- **Volume durable LSN (VDL)** — the _minimum_ of the segment durable
  points across all segments of the volume. The minimum is the whole
  point: a transaction's effects can span segments, so the volume may
  only expose a prefix that is durable _everywhere_.
- **Commit / visibility point** — a transaction may be reported committed
  only at or below the VDL.

Worked example: three segments report durable points 1050, 1020, 1080.
VDL = min(1050, 1020, 1080) = **1020**. Records 1021–1080 on the third
segment exist on a quorum but are _not yet volume-durable visibility_,
because segment 2 cannot yet show a consistent state past 1020.

## 4. Single-replica read assumptions

Reading from one replica (no Vr quorum) is a legitimate fast path — a
storage node serving a page read, a read replica applying from one copy —
but it is safe **only** under all of these assumptions. A review that
cannot point to where each is enforced is not done:

1. **Never read past the VDL.** A single replica may locally hold records
   beyond the VDL (it may have acked writes that later failed to reach a
   write quorum). Those records can be truncated or overwritten by
   recovery. Serving them exposes uncommitted — possibly aborted — data.
   The replica's local high-water mark is _not_ a read bound; the VDL is.
2. **Prefix consistency across segments.** Because the VDL is a minimum
   over segments, stitching single-replica reads from different segments
   at ≤ VDL still yields one consistent prefix of the log. Reading each
   segment up to _its own_ durable point breaks this and can show a
   transaction's later-segment effects without its earlier-segment ones.
3. **Monotone, authoritative watermark.** The VDL only moves forward and
   is issued by the writer/head (or recomputed as in rule 4). A _stale_
   watermark is safe — it only delays visibility. An _ahead_ watermark
   (bug, forged gossip, clock mix-up) is a correctness violation: treat
   watermark provenance as part of the trusted computing base.
4. **Recompute before resuming after failover.** After a crash or
   failover, no single-replica read resumes until the new head has formed
   a read quorum (Vr = 3) per segment, rebuilt the segment durable
   points, and republished the VDL. Skipping this is how reads leak
   pre-truncation records.
5. **Read-your-writes is a watermark wait, not a hope.** A client that
   must see its own commit waits until VDL ≥ its commit LSN; any replica
   read before that is a stale read by definition and must be labelled
   as such (bounded-staleness reads state their bound the same way).

## 5. Review checklist

- [ ] N, Vw, Vr stated per segment; Vw + Vr > N and 2·Vw > N shown, not asserted.
- [ ] Failure table computed in AZ units; single-AZ loss still forms Vw.
- [ ] Placement anti-affinity (2/AZ, host separation) enforced and re-checked after rebalancing.
- [ ] Write tolerance (N − Vw) and read tolerance (N − Vr) stated separately.
- [ ] VDL defined as the minimum of segment durable points; commit point ≤ VDL.
- [ ] Single-replica reads bounded by VDL, with rules 1–5 of §4 each traced to code/config.
- [ ] Failover path recomputes durable points from a read quorum before reads resume.

## References

- Verbitski et al., _Amazon Aurora: Design Considerations for High
  Throughput Cloud-Native Relational Databases_, SIGMOD 2017 — the
  Vw = 4/6, Vr = 3/6 quorum model and segment/protection-group design.
- developing-today/code#25122 (this reference's tracking issue),
  #21513 (source batch), #18437, #20785.
