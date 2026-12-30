# Track F Supplement (F64-F66): Linux cgroups v2 Memory Protection (memory.min/low/high/max) & Reclaim

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track F (Cloud Infrastructure, Containers, Networking & Edge) -- `F64`, `F65`, `F66`
- **Created**: 2026-12-12T07:09:30Z

## 1. Scope & Motivation

Setting only a hard container memory limit (`memory.max`) turns every brief
allocation burst or page-cache spike into an abrupt kernel OOM kill, while
leaving containers unprotected lets noisy batch jobs evict the working set of
latency-sensitive services. Linux cgroups v2 replaces cgroups v1's deprecated
soft limits with four composable hierarchical memory thresholds.

## 2. The Four cgroups v2 Memory Boundaries (`F64`)

| Control File      | Semantics                                                                                                                    | OOM Killer Triggered?                                            | Hierarchical Constraint                                                                        |
| ----------------- | ---------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| **`memory.min`**  | Hard memory protection; never reclaimed under normal pressure                                                                | No (unless unprotected memory is totally exhausted)              | Bounded by ancestor `memory.min` values                                                        |
| **`memory.low`**  | Best-effort protection; reclaimed only if unprotected cgroups have no reclaimable pages; proportional reclaim above boundary | No                                                               | Bounded by ancestor `memory.low`; overcommitted children share parent allowance proportionally |
| **`memory.high`** | Throttle & heavy synchronous reclaim boundary; slows allocating processes to relieve pressure                                | **Never** (limit may temporarily be breached under extreme load) | Enforced independently per cgroup                                                              |
| **`memory.max`**  | Hard memory cap; triggers synchronous reclaim followed by cgroup OOM kill if reclaim fails                                   | **Yes**                                                          | Enforced independently per cgroup                                                              |

Primary references:

- Linux Kernel Documentation -- Control Group v2 (`memory.*` interface): https://docs.kernel.org/admin-guide/cgroup-v2.html

## 3. Throttling, `O_NONBLOCK` & Hierarchical Protection (`F65`)

- **Using `memory.high` as an Early-Warning Valve**: Setting `memory.high`
  below `memory.max` (e.g., 85%-90% of `memory.max`) forces heavy kernel reclaim
  and throttles runaway allocators so an external supervisor (such as
  `systemd-oomd` or a graceful drainer) can intervene before a hard OOM kill.
- **Dynamic Limit Reduction with `O_NONBLOCK`**: Opening `memory.high` with
  `O_NONBLOCK` bypasses synchronous reclaim in the admin process when shrinking
  a cgroup's limit, deferring reclaim to the workload's next charge request.
- **Ancestor Propagation**: Setting `memory.low` or `memory.min` on a leaf
  container has zero effect unless every ancestor cgroup up the hierarchy also
  delegates sufficient `memory.low` / `memory.min`.

## 4. Container & Host Sizing Guidelines for ID (`F66`)

1. **Protect Critical Daemons with `memory.low`**: Assign `memory.low` (backed
   by ancestor slice allocations) to databases and ingress proxies so transient
   build or batch jobs cannot evict their hot page cache.
2. **Pair `memory.high` Below `memory.max` for Bursty Services**: Give
   allocators a reclaim buffer before hitting `memory.max` so garbage-collected
   or cache-heavy runtimes shed caches instead of suffering sudden `SIGKILL`.
3. **Avoid Overcommitting `memory.low` Beyond Available Physical RAM**: Keep the
   sum of protected `memory.low` budgets below host RAM minus kernel reserves so
   the kernel retains reclaimable headroom.
   | Control File | Semantics | OOM Killer Triggered? | Hierarchical Constraint |
   | --- | --- | --- | --- |
   | **`memory.min`** | Hard memory protection; never reclaimed under normal pressure | No (unless unprotected memory is totally exhausted) | Bounded by ancestor `memory.min` values |
   | **`memory.low`** | Best-effort protection; reclaimed only if unprotected cgroups have no reclaimable pages; proportional reclaim above boundary | No | Bounded by ancestor `memory.low`; overcommitted children share parent allowance proportionally |
   | **`memory.high`** | Throttle & heavy synchronous reclaim boundary; slows allocating processes to relieve pressure | **Never** (limit may temporarily be breached under extreme load) | Enforced independently per cgroup |
   | **`memory.max`** | Hard memory cap; triggers synchronous reclaim followed by cgroup OOM kill if reclaim fails | **Yes** | Enforced independently per cgroup |
