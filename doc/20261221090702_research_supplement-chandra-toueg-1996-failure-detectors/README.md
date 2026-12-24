# Research Supplement: Chandra & Toueg (1996) -- Unreliable Failure Detectors for Reliable Distributed Systems

- **Track / Slice**: Track A (A643-A645)
- **Batch**: `21513-b484` (`code-producer-seat`)
- **Base Commit**: `8526ff8eaa0512d7a334aac0209e6070480c1c89`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: Tushar Deepak Chandra and Sam Toueg, _Unreliable Failure Detectors for Reliable Distributed Systems_, Journal of the ACM, Vol. 43, No. 2, pp. 225-267, March 1996 ([UT Austin PDF](https://www.cs.utexas.edu/~lorenzo/corsi/cs380d/papers/p225-chandra.pdf); [Cornell Failure Detectors bibliography](https://www.cs.cornell.edu/info/people/sam/FDpapers.html))

## 1. Core Insight: Encapsulating Partial Synchrony

In a purely asynchronous distributed system with crash failures, Consensus is impossible (FLP 1985). Chandra and Toueg (1996) separate **timing/synchrony assumptions** from **agreement logic** by augmenting asynchronous processes with local **unreliable failure detector** modules.

Each failure detector module outputs a set of processes it currently suspects to have crashed. Crucially, a failure detector may make mistakes (falsely suspecting correct processes, or reversing prior suspicions), yet algorithms proved against its abstract properties remain safe even when suspicions are wrong: a correct process erroneously suspected by all others must still obey the protocol specification (for instance, delivering the exact same Atomic Broadcast sequence as every other correct process).

## 2. Completeness, Accuracy, and the Eight Classes

Failure detectors are specified via two orthogonal abstract properties:

- **Completeness** (liveness of detection): requires that every process that actually crashes is eventually suspected.
  - _Strong completeness_: Eventually, every crashed process is permanently suspected by **every** correct process.
  - _Weak completeness_: Eventually, every crashed process is permanently suspected by **some** correct process.
- **Accuracy** (restriction on false suspicions): constrains mistakes made against correct processes.
  - _Strong accuracy_: No process is suspected before it crashes.
  - _Weak accuracy_: Some correct process is never suspected.
  - _Eventual strong accuracy_: After some time, no correct process is ever suspected.
  - _Eventual weak accuracy_: After some time, at least one correct process is never suspected.

Combining 2 completeness properties with 4 accuracy properties yields **8 failure detector classes**. Chandra and Toueg define **reducibility** between failure detectors and prove that weak completeness can be transformed into strong completeness via distributed gossip, collapsing the 8 classes down to 4 equivalence classes.

## 3. Key Theorems: `<>W` and Consensus / Atomic Broadcast Equivalence

| Result                                        | Summary                                                                                                                                                                                                                                                                                                                                                         |
| --------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Solving Consensus with `<>W` / `<>S`**      | `<>W` (weak completeness + eventual weak accuracy) is sufficient to solve Consensus in asynchronous systems with a majority of correct processes (`n > 2f`). In the companion paper (Chandra, Hadzilacos, and Toueg, JACM 43:4, July 1996), `<>W` is proved to be the **weakest** failure detector for solving Consensus under a majority of correct processes. |
| **Safety despite continuous detector errors** | Safety (Agreement and Validity) of the rotating-coordinator Consensus algorithm holds even if the failure detector continuously malfunctions; detector properties are needed only for **termination** (liveness).                                                                                                                                               |
| **Consensus <-> Atomic Broadcast**            | Chandra and Toueg prove Consensus and Atomic Broadcast are equivalent in asynchronous systems with crash failures, so every failure-detector Consensus result (including `<>W` minimality) transfers directly to Atomic Broadcast.                                                                                                                              |

## 4. Engineering Takeaways for Distributed Coordination

1. **Decouple safety from timeout tuning**: Consensus and replicated state machines should guarantee safety strictly via quorum intersections (`n > 2f`) and epoch/ballot fencing, treating heartbeat timeouts solely as an unreliable failure detector driving leader election liveness.
2. **Expect false suspicions under GC pauses or packet bursts**: Protocols must tolerate a healthy node being falsely suspected without corrupting state or requiring manual intervention to rejoin once suspicions clear.
3. **Separate membership/heartbeat logic from agreement logic**: Modeling failure detection as an explicit module makes it clear which assumptions belong to network timing vs. deterministic state-machine safety.
