# Twitter Heron (SIGMOD 2015): Topology Master, Stream Manager, Heron Instances, and Backpressure

- **Batch**: `21513-b322` (`code-producer-seat`)
- **Track / Cells**: Track A (`A427`-`A429`)
- **Primary Source**: https://sands.kaust.edu.sa/classes/CS390G/S17/papers/Heron.pdf (Sanjeev Kulkarni et al., ACM SIGMOD 2015, pp. 239-250)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Per-Topology Container Architecture

Heron was built at Twitter to replace Apache Storm while preserving API compatibility and resolving Storm's resource-isolation, debugging, and backpressure limitations. Each topology runs inside scheduler-allocated containers with clean process isolation:

- **Topology Master (TM)**: Runs in one dedicated container per topology, managing topology lifecycle and physical plan coordination without sharing a global single-point-of-failure Nimbus across topologies.
- **Stream Manager (SM)**: Runs in each remaining container and handles all tuple routing between Heron Instances (both intra-container and across containers).
- **Metrics Manager (MM)**: Runs per container to collect and export local system and user metrics.
- **Heron Instance (HI)**: Unlike Storm workers that multiplex multiple spout/bolt tasks inside one JVM, each Heron Instance is a dedicated JVM process executing a **single** task of a spout or bolt, simplifying profiling, heap sizing, and fault isolation.
- **Wire protocol**: All Heron processes communicate using Protocol Buffers (protobufs).

## 2. Heron Instance Threading Model

The paper evaluates single-threaded vs. two-threaded designs for Heron Instances. In the single-threaded model, one thread owns the TCP channel to the local Stream Manager and processes incoming tuples; in the two-threaded model, a gateway thread handles communication with the local Stream Manager while a separate task-execution thread runs user spout/bolt logic.

## 3. Backpressure Mechanism

Rather than silently dropping tuples inside overloaded queues like Storm, Heron implements explicit **backpressure** so a topology runs at the speed of its slowest component:

- **Spout Backpressure / Stage-by-Stage Backpressure**: When a downstream Heron Instance falls behind, its local Stream Manager detects queue growth and initiates backpressure, throttling upstream Stream Managers and ultimately pausing local spouts.
- **Reaction time**: Signaling directly through Stream Managers keeps reaction time to flow-rate changes small regardless of topology depth.
- **Persistent backpressure**: If backpressure persists, data accumulates in upstream source queues; spouts may be configured to drop older data depending on topology semantics.

## 4. Tuple Failure Semantics

In Heron's benchmark configuration against Storm, tuple failures occur only due to timeouts (configured at 30 seconds in the paper's evaluation).

## 5. Verification Checklist (Static Audit)

- Confirm per-topology component roles: Topology Master (TM), Stream Manager (SM), Metrics Manager (MM), and single-task-per-JVM Heron Instances (HI).
- Confirm inter-process communication uses Protocol Buffers and contrast HI isolation against multi-task Storm workers.
- Confirm explicit backpressure throttles the topology to the slowest component's pace with bounded reaction time.
