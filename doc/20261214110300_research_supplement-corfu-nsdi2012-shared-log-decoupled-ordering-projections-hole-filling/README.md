# Research Supplement: CORFU (Balakrishnan et al., NSDI 2012) -- Shared Log Architecture for Flash Clusters

- **Batch**: `21513-b155` (`code-producer-seat`)
- **Track / Cells**: Track A (`A205`-`A207`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Mahesh Balakrishnan, Dahlia Malkhi, Vijayan Prabhakaran, Ted Wobber, Michael Wei, and John D. Davis, _"CORFU: A Shared Log Design for Flash Clusters"_ (NSDI 2012; [USENIX PDF](https://www.usenix.org/system/files/conference/nsdi12/nsdi12-final30.pdf), [Microsoft Research publication](https://www.microsoft.com/en-us/research/publication/corfu-a-shared-log-design-for-flash-clusters/)), covering decoupled ordering vs I/O, client-side projection maps, Vertical-Paxos-style reconfiguration, hole-filling, and SMR read-scaling trade-offs.

## 2. Decoupling Ordering from Data I/O (`A205`)

CORFU (_Clusters of Raw Flash Units_) presents a cluster of network-attached flash devices as a single, strongly consistent, append-only shared log:

- **Client-centric striping**: Each logical log position maps to a replicated set of fixed-size physical flash pages across different flash units via a compact **projection** map cached at clients.
- **Sequencer-only coordination**: To append, a client obtains the next logical log position (a lightweight integer counter) and then writes its payload directly to the mapped flash pages in parallel. Because data bytes never traverse a central leader, append throughput scales with aggregate cluster bandwidth (up to 200K appends/sec in the NSDI 2012 evaluation) while reads scale linearly with cluster size.

## 3. Projections, Reconfiguration & Fast Hole-Filling (`A206`)

- **Projections and Vertical-Paxos-style reconfiguration**: When a flash unit fails or joins, clients transition to a new epoch's projection map (patterned after Vertical Paxos) so only one concurrent reconfigurer succeeds, restoring availability in tens of milliseconds without moving existing data.
- **Hole-filling for crashed writers**: Because a client may obtain a log position and crash before writing its payload to the mapped flash pages, readers encountering an unwritten position can invoke CORFU's **hole-filling** primitive to seal that log position as junk (in under a millisecond), preventing a single slow or failed writer from stalling log playback.
- **Garbage collection**: CORFU presents an infinitely growing logical address space and reclaims trimmed log prefixes independently of logical offsets so applications never rewrite addresses.

## 4. State Machine Replication (`CORFU-SMR`) and Read Amplification (`A207`)

- **Shared-log SMR**: Replicas propose commands by appending to the CORFU log and execute commands by playing the log forward.
- **Read-amplification trade-off**: If `N` SMR servers independently poll and read the shared log at `T` commands/sec, the log absorbs `N * T` reads/sec. Systems built on shared logs must budget read fan-out or layer multicast/streaming dissemination (using the log as a gap-recovery backing store) when `N` grows large.

## 5. Actionable Engineering & Lint Takeaways

1. **Decouple lightweight sequence allocation from bulk payload replication in high-throughput logs**: Avoid routing full data payloads through a single consensus leader when network-attached storage replicas can accept parallel client writes.
2. **Always implement an explicit hole-filling / epoch-sealing protocol for decoupled sequencers**: A writer that crashes after acquiring a sequence number must never permanently wedge downstream log consumers.
3. **Account for `N * T` read amplification in shared-log SMR designs**: Pair log-backed replication with push/multicast delivery or batching when many replicas tail the same stream.

## 6. References

- [Balakrishnan et al., CORFU: A Shared Log Design for Flash Clusters (USENIX NSDI 2012 PDF)](https://www.usenix.org/system/files/conference/nsdi12/nsdi12-final30.pdf)
- [Microsoft Research: CORFU Publication Page](https://www.microsoft.com/en-us/research/publication/corfu-a-shared-log-design-for-flash-clusters/)
  This supplement synthesizes Mahesh Balakrishnan, Dahlia Malkhi, Vijayan Prabhakaran, Ted Wobber, Michael Wei, and John D. Davis, _"CORFU: A Shared Log Design for Flash Clusters"_ (NSDI 2012; [USENIX PDF](https://www.usenix.org/system/files/conference/nsdi12/nsdi12-final30.pdf), [Microsoft Research publication](https://www.microsoft.com/en-us/research/publication/corfu-a-shared-log-design-for-flash-clusters/)), covering decoupled ordering vs I/O, client-side projection maps, Vertical-Paxos-style reconfiguration, hole-filling, and SMR read-scaling trade-offs.
  CORFU (_Clusters of Raw Flash Units_) presents a cluster of network-attached flash devices as a single, strongly consistent, append-only shared log:
