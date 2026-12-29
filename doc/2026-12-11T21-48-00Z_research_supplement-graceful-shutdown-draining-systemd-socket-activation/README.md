# Research Supplement: Graceful Shutdown, `systemd` Socket Activation, and Crash-Only Safety (Track G: G43-G45)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track G (G43 coordinated SIGTERM/SIGINT draining in Tokio and Axum servers, G44 systemd socket activation LISTEN_FDS and sd_notify readiness/watchdog heartbeats, G45 crash-only design principles and bounded shutdown timeouts preventing WAL corruption on SIGKILL)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

Self-hosted ID servers are routinely restarted during upgrades, OS reboots, and container rollouts. Abrupt exits drop in-flight WebSocket edits and HTTP writes, while hanging shutdown handlers stall deployments until `systemd` or Kubernetes sends `SIGKILL`:

1. How should Tokio and Axum coordinate `SIGTERM`/`SIGINT` reception, readiness flipping, in-flight request draining, and WebSocket close handshakes?
2. How do `systemd` socket activation (`LISTEN_FDS`) and `sd_notify` enable zero-downtime restarts and deterministic readiness/liveness supervision?
3. Why must storage layers still remain 100% crash-safe under sudden `SIGKILL` or power loss even when graceful shutdown is implemented?

## 2. Primary Source Findings

### 2.1 Tokio and Axum Graceful Shutdown Coordination (G43)

Tokio's shutdown guide recommends a three-part pattern: (1) trigger shutdown via `tokio::signal` (`SIGINT` / `SIGTERM`), (2) broadcast cancellation to all background tasks via a `CancellationToken` or `watch`/`broadcast` channel, and (3) wait for in-flight tasks to finish by holding a `TaskTracker` or cloning an `mpsc::Sender` whose channel closes only when every worker drops its clone (see [Tokio: Graceful Shutdown](https://tokio.rs/tokio/topics/shutdown)).

In Axum, `axum::serve(listener, app).with_graceful_shutdown(signal)` stops accepting new TCP connections immediately once `signal` resolves and waits for active HTTP/1.1 and HTTP/2 requests to finish (see [Axum WithGracefulShutdown Documentation](https://docs.rs/axum/latest/axum/serve/struct.WithGracefulShutdown.html)).

- **Long-lived WebSocket / SSE pitfall**: `with_graceful_shutdown` waits indefinitely if open WebSocket or SSE streams never terminate; handlers must listen on the shared shutdown token, send a WebSocket `Close(1001 Going Away)` frame, and exit cleanly within a bounded grace period (e.g., 10-15s).

### 2.2 `systemd` Socket Activation and `sd_notify` (G44)

With `systemd` socket activation (`Type=notify` + matching `.socket` unit), `systemd` binds and owns the listening TCP/Unix socket before the ID daemon starts and passes the pre-bound file descriptor via `LISTEN_FDS` (see [systemd.socket Manual](https://www.freedesktop.org/software/systemd/man/latest/systemd.socket.html) and [systemd.service Manual](https://www.freedesktop.org/software/systemd/man/latest/systemd.service.html)).

- **Zero-dropped-connection restarts**: During a binary upgrade or restart, incoming client connections queue cleanly in the kernel socket backlog owned by `systemd` while the old process drains and the new process boots -- eliminating `ECONNREFUSED` windows without a separate load balancer.
- **Explicit readiness and watchdog**: Calling `sd_notify("READY=1")` only after storage recovery and listener startup finish tells `systemd` the service is live, while periodic `WATCHDOG=1` pings let `systemd` automatically restart deadlocked daemons (see [sd_notify Manual](https://www.freedesktop.org/software/systemd/man/latest/sd_notify.html)).

### 2.3 Crash-Only Storage Hygiene (G45)

Graceful shutdown is an **optimization for clean UX**, never a **correctness requirement** for durability:

- **Bounded grace window**: Enforce a hard internal shutdown timeout strictly shorter than `TimeoutStopSec` (e.g., 15s internal vs. 30s `systemd`/Kubernetes `terminationGracePeriodSeconds`) so the process logs stuck tasks and exits cleanly instead of being silently `SIGKILL`ed.
- **Crash-safe persistence**: Because power loss and OOM kills bypass all signal handlers, every SQLite/journal/blob write must rely on WAL/fsync atomicity so recovery after `SIGKILL` is identical to recovery after a clean restart.

## 3. Design Implications for ID

| Lifecycle Stage       | Recommended Default for ID                                                     | Guardrail                                                                      |
| :-------------------- | :----------------------------------------------------------------------------- | :----------------------------------------------------------------------------- |
| Signal handling       | Handle both `SIGINT` and `SIGTERM` via one shared `CancellationToken`          | Flip `/readyz` to `503` immediately before draining                            |
| WebSocket / SSE drain | Listen on shutdown token; send `Close(1001)` and flush pending frames          | Enforce a hard 10-15s drain deadline so stuck clients cannot block exit        |
| Linux service deploy  | Support `LISTEN_FDS` socket activation + `sd_notify` (`READY=1`, `STOPPING=1`) | Fall back seamlessly to normal `TcpListener::bind` when `LISTEN_FDS` is absent |
| Durability            | Treat `SIGKILL` at any millisecond as a normal test case                       | Checkpoint WAL on clean shutdown as an optimization only, never for safety     |

## 4. Open Questions and Follow-Up Hooks

- Should `pkgs/id` accept `LISTEN_FDS` via `listenfd` (or direct FD 3 check on Unix) so self-hosters on Linux can deploy zero-downtime `systemd` socket-activated units out of the box?
- Should ID's shutdown sequence log the names of any background tasks still running after 5 seconds to make hung-shutdown debugging immediate?

## 5. Primary Sources

1. [Tokio: Graceful Shutdown Guide](https://tokio.rs/tokio/topics/shutdown)
2. [Axum `WithGracefulShutdown` Documentation](https://docs.rs/axum/latest/axum/serve/struct.WithGracefulShutdown.html)
3. [systemd.socket Manual](https://www.freedesktop.org/software/systemd/man/latest/systemd.socket.html)
4. [sd_notify Manual](https://www.freedesktop.org/software/systemd/man/latest/sd_notify.html)
5. [systemd.service Manual](https://www.freedesktop.org/software/systemd/man/latest/systemd.service.html)
   | Lifecycle Stage | Recommended Default for ID | Guardrail |
   | :--- | :--- | :--- |
   | Signal handling | Handle both `SIGINT` and `SIGTERM` via one shared `CancellationToken` | Flip `/readyz` to `503` immediately before draining |
   | WebSocket / SSE drain | Listen on shutdown token; send `Close(1001)` and flush pending frames | Enforce a hard 10-15s drain deadline so stuck clients cannot block exit |
   | Linux service deploy | Support `LISTEN_FDS` socket activation + `sd_notify` (`READY=1`, `STOPPING=1`) | Fall back seamlessly to normal `TcpListener::bind` when `LISTEN_FDS` is absent |
   | Durability | Treat `SIGKILL` at any millisecond as a normal test case | Checkpoint WAL on clean shutdown as an optimization only, never for safety |
