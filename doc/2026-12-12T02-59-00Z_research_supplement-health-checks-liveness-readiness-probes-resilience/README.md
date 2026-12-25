# Track G Supplement (G52-G54): Health Checks, Liveness vs. Readiness Probes & Cascading-Restart Prevention

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track G (Observability, Operations & Diagnostics) -- `G52`, `G53`, `G54`
- **Created**: 2026-12-12T02:59:00Z

## 1. Scope & Motivation

Orchestrators, load balancers, and systemd supervisors rely on HTTP/TCP/gRPC health
probes to decide when an ID instance is ready to serve traffic and when a deadlocked
process must be restarted. Conflating **liveness** (is the process wedged?) with
**readiness** (can it serve requests right now?) is one of the most common causes of
cascading outages during transient dependency hiccups.

## 2. Startup, Liveness & Readiness Probes (`G52`)

| Probe Type          | Question Answered                                                  | Action on Failure                                                        | Independent Execution                                                   |
| ------------------- | ------------------------------------------------------------------ | ------------------------------------------------------------------------ | ----------------------------------------------------------------------- |
| **Startup Probe**   | Has slow initialization (DB migration, index warm-up) finished?    | Kills & restarts container if never succeeds within budget               | Blocks liveness and readiness probes until it succeeds once             |
| **Liveness Probe**  | Is the process alive and making forward progress (not deadlocked)? | Kills and restarts the container                                         | Runs periodically forever after startup; does **not** wait on readiness |
| **Readiness Probe** | Can this instance currently accept client traffic?                 | Removes pod/instance from load balancer / Service endpoints (no restart) | Runs periodically in parallel with liveness                             |

Primary references:

- Kubernetes Liveness, Readiness, and Startup Probes concepts: https://kubernetes.io/docs/concepts/workloads/pods/probes/
- Configure Liveness, Readiness, and Startup Probes (Kubernetes): https://kubernetes.io/docs/tasks/configure-pod-container/configure-liveness-readiness-startup-probes/

## 3. Preventing Cascading Restarts (`G53`)

- **Never Check External Dependencies in Liveness**: If `/livez` fails whenever an
  upstream database, S3 bucket, or peer relay has a 10-second blip, the orchestrator
  will restart every healthy ID instance simultaneously -- turning a brief upstream
  hiccup into a full cold-start thundering herd.
- **Reserve Liveness for Unrecoverable Local State**: `/livez` should verify only
  that the HTTP/async runtime can schedule a lightweight task and that no internal
  watchdog has tripped.
- **Tie Readiness to Local Serving Capacity & Drain State**: `/readyz` should return
  `503 Service Unavailable` during startup warm-up, when local storage is unavailable,
  or immediately upon receiving `SIGTERM` so load balancers stop sending new traffic
  during graceful shutdown draining.

## 4. Endpoint Contract for ID (`G54`)

1. Expose separate, unauthenticated-on-admin-port endpoints: `/livez` (fast in-process
   runtime check) and `/readyz` (storage/index initialized + not draining).
2. Protect slow cold-start migrations or index rebuilds with a **startup probe**
   rather than inflating `livenessProbe.initialDelaySeconds`, keeping post-startup
   deadlock detection fast.
3. Keep probe handlers cheap (< 10 ms), non-blocking, and excluded from noisy
   per-request info logs so frequent 5-10s probes never drown operational telemetry.
   | Probe Type | Question Answered | Action on Failure | Independent Execution |
   | --- | --- | --- | --- |
   | **Startup Probe** | Has slow initialization (DB migration, index warm-up) finished? | Kills & restarts container if never succeeds within budget | Blocks liveness and readiness probes until it succeeds once |
   | **Liveness Probe** | Is the process alive and making forward progress (not deadlocked)? | Kills and restarts the container | Runs periodically forever after startup; does **not** wait on readiness |
   | **Readiness Probe** | Can this instance currently accept client traffic? | Removes pod/instance from load balancer / Service endpoints (no restart) | Runs periodically in parallel with liveness |
