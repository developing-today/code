# Starter: `mimalloc` v3.7.2 Tiered Secure Modes and Rust Global Allocator Upgrade (`2026`)

- **Tier**: `r1` (Starter / Runbook Seed)
- **Lane**: `languages-apps-runtimes` (Lane 3, Batch 049)
- **Date**: `2026-12-23`
- **Tracking**: `Refs #20785`
- **Deep Dive (`r2`)**: [`mimalloc` `v3.6.1`–`v3.7.2` Oct–Nov 2026 Refresh](./mimalloc-v361-to-v372-oct-nov-2026-refresh-mte-pac-tagging-tiered-mi-secure-theap-exit-fixes-and-wasi-footprint-2026.md)

## Upgrade Checklist

1. **Target `mimalloc v3.7.2+` (avoid `v3.0.x` internal branches)**: Captures `#1518` thread-exit `theap` UAF fixes, `#1525` callback lock-reentrancy fixes, and `#1488` Rust `realloc` memory savings.
2. **Pick the right `MI_SECURE` tier**: Enable `MINIMAL` (~1% overhead, guarded `mi_process_t` metadata) for latency-critical services, `BASIC` (free-list encoding + double-free checks) for internet-facing `fleet`/`id` daemons, or full `SECURE` (~10% overhead) for untrusted-input parsers.
3. **Set `MI_ENV_PREFIX` in shared libraries**: Prevents environment-variable collisions when multiple components link `mimalloc` in one process.
4. **Avoid raw `fork()` in multi-threaded processes**: Use `std::process::Command` (`posix_spawn`) rather than bare `fork()` to sidestep multi-threaded `v3` fork-hang edge cases.
