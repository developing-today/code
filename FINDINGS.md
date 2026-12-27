# Issue #24735: HTTP/2 Ingress Exploration - Findings

## Read-Only Exploration Summary (origin/main, HEAD 94d76bc55c7b)

### Key Finding: **No actual in-repo HTTP/2 ingress server/proxy implementation was found.**

All matches were either:
- Dependency enablement surface (Pavex hyper `http2` feature)
- Plain axum/hyper serving with **no** HTTP/2-specific handling
- cloudflared outbound tunnel `--protocol http2` (transport-only, not in-repo ingress)
- Unrelated `SETTINGS`/`WINDOW_UPDATE` strings in custom mux protocol

### Files Examined & Evidence

| File | Finding |
|---|---|
| `pkgs/id/crates/id-web/src/security.rs:177-179` | Built-in `axum::serve` listener is **plain HTTP only**; HTTPS only via proxy |
| `pkgs/id/crates/id-web/src/lib.rs:1301` | `axum::serve(listener, router)` ingress path — HTTP only |
| `pkgs/id/crates/id-web/Cargo.toml` | axum/tower web stack; **no HTTP/2 feature/config evidence** |
| `pkgs/pavex/libs/pavex/Cargo.toml` | `hyper = { version = "0.14", features = ["server", "http1", "http2", "tcp"] }` — feature flag only, **no HTTP/2 server code in repo** |
| `pkgs/pavex/examples/realworld/api_server/src/bin/api.rs` | Binds/serves via `pavex::hyper::Server` (hyper 0.14 server) |
| `pkgs/pavex/examples/skeleton/app_server_sdk/src/lib.rs` | Generated `hyper::server::Builder` + `serve(make_service_fn)` wiring; **no explicit HTTP/2 frame/window/reset settings** |
| `pkgs/web-gen-api-axum/src/main.rs` | `axum::Server::bind(...).serve(...)` (axum 0.6/hyper 0.14 style) |
| `pkgs/web-gen-api-axum/Cargo.toml` | axum 0.6.4/hyper 0.14.27 deps; **no explicit h2/http2 tuning** |
| `pkgs/idp-provider/src/main.rs` | `axum::serve(TcpListener, app)` ingress — **plain HTTP** |
| `pkgs/deploy/services.nix:593-596` | `cloudflared ... --protocol http2` — **outbound tunnel transport only**, not in-repo HTTP/2 ingress server |
| `pkgs/id/src/serve_proxy_mux.rs` | Custom mux credit-accounting; WINDOW_UPDATE/DATA flow-control for **serve_proxy mux protocol**, NOT HTTP/2 ingress |
| `pkgs/id/src/serve_proxy.rs` | Custom frame/window credit primitives (`WindowUpdate`, `FlowWindow`) — mux protocol |
| `pkgs/id/src/serve_proxy_route.rs` | Routes WINDOW_UPDATE through mux/accounting — **mux protocol only** |
| `pkgs/id/src/serve_proxy_keepalive.rs` | Keepalive/jitter logic; notes DATA/WINDOW_UPDATE behavior — **mux protocol only** |

### HTTP/2-Related Artifacts (non-ingress)
- `pkgs/id/src/serve_proxy*.rs` test modules: `serve_proxy.rs:548-870` (proptest suite), `serve_proxy_mux.rs:288-500+` (proptest suite) — test WINDOW_UPDATE, CreditOverrun, flow-control invariants
- `pkgs/id/tests/serve_proxy_route_slice.rs`: Integration oracles for live mux/leg routing — WINDOW_UPDATE as source-leg credit mutation
- `pkgs/id/tests/serve_proxy_e2e.rs`: End-to-end ciphertext forwarding through serve-proxy broker

### No HTTP/2 ingress found in:
- `nix/`, `pkgs/deploy/`, `config/` — no nginx/envoy/gRPC/tonic/h2 server ingress config/code path
- `pkgs/fleet` — no tonic/h2 server ingress

## Conclusion: Focused Test Viability

**No in-repo HTTP/2 ingress server/proxy behavior/config exists to target with a focused test.**

- The only HTTP/2-adjacent code is the **custom serve-proxy mux protocol** (`pkgs/id/src/serve_proxy*.rs`) with its own WINDOW_UPDATE/DATA flow-control, frame types, and credit accounting — entirely separate from HTTP/2.
- `cloudflared --protocol http2` in `pkgs/deploy/services.nix` is an **outbound tunnel transport**, not an in-repo HTTP/2 ingress server/proxy.
- Pavex's `http2` feature flag and hyper 0.14 `http2` support exist only as dependency enablement; no HTTP/2 server code wires them in the repo.

### Smallest Provable Slice (if tied to existing semantics)

A focused test **can** exercise the existing custom `serve_proxy` mux WINDOW_UPDATE/credit invariants, with evidence in:

- `pkgs/id/src/serve_proxy_mux.rs` — `CreditWindow::grant`, `ErrorReason::CreditOverrun`, window ceiling bounds
- `pkgs/id/src/serve_proxy.rs` — `INITIAL_CONNECTION_CREDIT: u64 = 1024 * 1024`, WINDOW_UPDATE payload decoding, stream/conconnection credit
- `pkgs/id/tests/serve_proxy_route_slice.rs` — oracles for WINDOW_UPDATE as source-leg credit mutation, bounded control flood, enqueue_control rejection without credit

These are **not HTTP/2 frame/window/reset tests** but rather **serve-proxy mux protocol tests** at the frame/credit level.

**Final answer: No in-repo HTTP/2 ingress path exists. The smallest viable test target is the existing serve-proxy mux WINDOW_UPDATE/credit invariant suite (files above), not HTTP/2.**