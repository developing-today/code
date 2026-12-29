# Research Supplement: Fluent Bit -- Chunk Buffering, `Mem_Buf_Limit` & Filesystem Backpressure

- **Batch**: `21513-b128` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G166`-`G168`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Fluent Bit's memory and filesystem chunk buffering model, `Mem_Buf_Limit` pause/resume mechanics, and `storage.max_chunks_up` backpressure controls from [Fluent Bit: Buffering](https://docs.fluentbit.io/manual/data-pipeline/buffering), [Fluent Bit 4.0: Buffering and Storage](https://docs.fluentbit.io/manual/4.0/administration/buffering-and-storage), and [Fluent Bit 4.0: Backpressure](https://docs.fluentbit.io/manual/4.0/administration/backpressure).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Memory Buffering (`storage.type: memory`) & `Mem_Buf_Limit`

- **Default In-Memory Mode**: By default (`storage.type: memory`), Fluent Bit buffers chunks exclusively in RAM. Setting `Mem_Buf_Limit` on an input plugin caps the bytes that input may hold in memory to protect the process from OOM kills under downstream stalls.
- **Pause/Resume & Plugin-Specific Data Loss**: When an input exceeds `Mem_Buf_Limit`, Fluent Bit pauses ingestion and logs `[input] <name> paused (mem buf overlimit)`, resuming with `resume (mem buf overlimit)` once chunks flush. While the `tail` plugin tracks its file offset and can resume reading (unless a log file rotates while paused), streaming network inputs such as `tcp` can discard incoming data while paused.
- **Scope Boundary**: `Mem_Buf_Limit` applies **only** when `storage.type` is `memory`; it is ignored once `storage.type: filesystem` is enabled.

### 2.2 Filesystem Buffering (`storage.type: filesystem`) & `storage.max_chunks_up`

- **Dual-Write `mmap(2)` Model**: Memory and filesystem buffering are not mutually exclusive. With `storage.type: filesystem`, newly created chunks are written to memory and mapped to disk via `mmap(2)`. A chunk resident in memory and backed on disk is in the **up** state (ready for delivery and accepting records).
- **Bounding Resident RAM (`storage.max_chunks_up`)**: Fluent Bit caps total **up** chunks across the engine via `storage.max_chunks_up` (default `128`). Once that limit is reached, new chunks are created in the **down** state -- stored only on the filesystem without consuming RAM -- until active chunks flush and free up memory slots.

## 3. Architecture & Operational Guardrails

| Hazard                                                      | Root Cause                                                                                       | Guardrail                                                                                                                          |
| ----------------------------------------------------------- | ------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------- |
| Silent data loss during downstream outages                  | Relying on `storage.type: memory` + `Mem_Buf_Limit` on network inputs or fast-rotating log files | Enable `storage.type: filesystem` on critical inputs so backlogged chunks spill to disk (`down` state) instead of pausing/dropping |
| Misconfigured memory cap on disk-backed inputs              | Setting `Mem_Buf_Limit` expecting it to throttle `storage.type: filesystem` inputs               | Control RAM footprint under filesystem buffering via `storage.max_chunks_up` and per-input `storage.pause_on_chunks_overlimit`     |
| Unbounded disk consumption during prolonged backend outages | Enabling filesystem buffering without a disk quota on ephemeral container volumes                | Bound filesystem backlog per input (`storage.total_limit_size`) and alert on queued chunk growth                                   |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Buffering -- Fluent Bit Official Manual](https://docs.fluentbit.io/manual/data-pipeline/buffering)
- [Buffering and Storage (4.0) -- Fluent Bit Official Manual](https://docs.fluentbit.io/manual/4.0/administration/buffering-and-storage)
- [Backpressure (4.0) -- Fluent Bit Official Manual](https://docs.fluentbit.io/manual/4.0/administration/backpressure)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Silent data loss during downstream outages | Relying on `storage.type: memory` + `Mem_Buf_Limit` on network inputs or fast-rotating log files | Enable `storage.type: filesystem` on critical inputs so backlogged chunks spill to disk (`down` state) instead of pausing/dropping |
  | Misconfigured memory cap on disk-backed inputs | Setting `Mem_Buf_Limit` expecting it to throttle `storage.type: filesystem` inputs | Control RAM footprint under filesystem buffering via `storage.max_chunks_up` and per-input `storage.pause_on_chunks_overlimit` |
  | Unbounded disk consumption during prolonged backend outages | Enabling filesystem buffering without a disk quota on ephemeral container volumes | Bound filesystem backlog per input (`storage.total_limit_size`) and alert on queued chunk growth |
