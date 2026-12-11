# Signed fixture VM HTTP binding prerequisite (#19744)

Lane: oc-code-06. This slice makes the disposable Cargo example reachable from a separate VM client without changing production CLI or signed admission. It does not wire or verify the file/iroh VM matrix.

Atlas public-surface search `19744 signed_world_e2e VM fixture provenance roc-screen`, query_id `01a2475c-10b5-733c-a34d-ef14eeb81124`, ceiling **shareable**, returned no hits (not evidence of absence).

## Contract

Keep `signed_world_e2e PORT [screen|text-counter]` loopback-only by default. Add paired opt-in `--bind IPV4 --allowed-host HOST` arguments for isolated test networks, e.g. `signed_world_e2e 4187 screen --bind 0.0.0.0 --allowed-host chromium_server`. The Host allowlist is exactly that host, never a wildcard. The fixture has unauthenticated HTTP access by design: never expose it on a production or untrusted network. Parse the complete command line before listener binding, endpoint creation, or temporary state. Reject unknown, duplicate, incomplete, unsafe host, zero-port and trailing arguments.

The Iroh endpoint remains loopback-only with relays disabled. Fresh per-process publisher, exact trust key, signed bundle installation, normal browser consent, records binding and all production APIs stay unchanged.

**Verified when:** a standalone Rust test invocation proves old calls retain defaults, explicit VM binding retains the exact host, and invalid arguments fail. Oracle: declared command-line grammar, exhaustive valid port domain, and exact config equality. This tests configuration, not HTTP serving or browser admission. Full example compilation and cross-VM behavior need separate evidence.

## Remaining work

Package the example for VM checks, configure independently disposable signed fixtures for file/iroh servers without replacing unrelated lobbies, support external signed browser URLs, and run all five cases across both browsers and backends. Keep hosted Firefox independent and never enable Chromium inside the Nix build sandbox.
