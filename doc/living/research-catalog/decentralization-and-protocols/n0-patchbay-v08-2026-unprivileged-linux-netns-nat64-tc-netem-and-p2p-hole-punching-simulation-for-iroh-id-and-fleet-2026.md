# `n0-computer/patchbay` (`v0.8.0`, Dec 2026): Unprivileged Linux Network-Namespace Simulation for NAT64, `tc netem`, Carrier Pulls & P2P Hole-Punching in `iroh`, `id`, and `fleet`

- **Slug**: `n0-patchbay-v08-2026-unprivileged-linux-netns-nat64-tc-netem-and-p2p-hole-punching-simulation-for-iroh-id-and-fleet-2026`
- **Category**: P2P Network Simulation, NAT Traversal Testing & Transport Verification
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Last Verified**: `2026-12-28`
- **Next Refresh**: `2027-03-28`
- **Tracking**: `Refs #20785`
- **Primary Upstream**: [`n0-computer/patchbay`](https://github.com/n0-computer/patchbay) (dual Apache-2.0 / MIT; latest tagged release **`patchbay-v0.8.0`**, Dec 2026, with active `main` commits through Dec 26, 2026)

## 1. Executive Summary

Testing peer-to-peer transports (`iroh`, `noq`, `iroh-gossip`, `iroh-blobs`, WireGuard, or WebRTC) on `localhost` hides the failure modes that dominate real deployments: symmetric CGNAT, IPv6-only NAT64 translators, RFC 6092 home firewalls, captive portals, asymmetric lossy Wi-Fi/4G uplinks, and cable-pull/interface-roaming transitions. In 2026, `n0-computer` extracted and matured **`patchbay`**—a Rust library, TOML simulation runner, and web devtools suite that builds multi-router, multi-region topologies out of **unprivileged Linux user and network namespaces** wired with `veth` pairs, `nftables`, and `tc` qdiscs ([`n0-computer/patchbay`](https://github.com/n0-computer/patchbay)).

Key technical takeaways as of **`patchbay-v0.8.0`** and late-December 2026 `main`:

1. **Zero `sudo` at Runtime, Real Kernel Stacks**: Calling `patchbay::init_userns()` before thread spawn enters an unprivileged Linux user namespace with full networking capabilities, giving every simulated router and device an isolated kernel TCP/UDP/IPv4/IPv6 stack that tears down automatically when `Lab` drops ([`n0-computer/patchbay`](https://github.com/n0-computer/patchbay)).
2. **Production-Proven on `iroh` and `iroh-gossip`**: `n0` runs `patchbay` directly in `iroh` CI (relay connectivity in `v1.1.0`, `noq::SendStream::set_affinity` multipath tests in `v1.5.0`, bumped again in `v1.6.0` PR `#4737`) and used a 10-node `patchbay` lab with 1 Mbit/s links to validate `iroh-gossip 0.102` backpressure, reducing broadcast latency from **12 s to 20 ms** while restoring full publisher send rate from **30–75%** ([`n0-computer/iroh` Releases](https://github.com/n0-computer/iroh/releases); [Iroh Gossip Road to 1.0](https://www.iroh.computer/blog/iroh-gossip-road-to-1-0)).
3. **Rich NAT, NAT64, Firewall & Fault-Injection Primitives**: Ships 9 `RouterPreset` profiles (including `IspCgnatSymmetric`, `IspV6` with userspace SIIT NAT64 on `64:ff9b::/96`, `Corporate`, `Hotel`, and `Cloud`), runtime NAT/route/uplink mutation (`replug`, `carrier_down`/`carrier_up`, `flush_nat_state`), and multi-region latency/link-break fault injection ([`n0-computer/patchbay`](https://github.com/n0-computer/patchbay)).
4. **Late-December 2026 `main` Upgrades**: Recent commits (`#112`, `#113`, Dec 26, 2026) replace `nix` with `rustix` across the workspace and add deterministic lab seeds, in-order `netem`, structured `tc` error reporting, and queue statistics, alongside an earlier UID-preserving `init_userns` rework and `Iface::carrier_down`/`carrier_up` ([`n0-computer/patchbay`](https://github.com/n0-computer/patchbay)).

## 2. Architecture & Unprivileged Execution Model

Each `Lab` creates a lab-scoped root network namespace hosting an Internet Exchange (IX) bridge that interconnects all top-level routers, while every router and device gets its own dedicated Linux network namespace linked via `veth` pairs ([`n0-computer/patchbay`](https://github.com/n0-computer/patchbay)).

- **Per-Namespace Workers (No Manual `setns`)**: Every namespace lazily spawns a single-threaded Tokio async worker (`device.spawn(...)`) and a sync worker (`device.run_sync(...)`). Callers can also launch dedicated OS threads (`spawn_thread`), async or sync subprocesses (`spawn_command`, `spawn_command_sync`), or built-in traffic reflectors (`spawn_reflector`) via lightweight, cloneable `Device`, `Router`, and `Ix` handles.
- **Host Prerequisites**: Linux (bare-metal, VM, or CI container) with `tc` and `nft` in `PATH` and unprivileged user namespaces enabled (`sysctl kernel.unprivileged_userns_clone=1`). On Ubuntu 24.04+ hosts enforcing AppArmor userns restrictions, CI runners must set `sysctl -w kernel.apparmor_restrict_unprivileged_userns=0`.
- **Lifecycle & Cleanup**: Namespace file descriptors are held in-process; dropping `Lab` shuts down workers and destroys all virtual interfaces, `nftables` tables, and namespaces with no leaked host state.
- **macOS Development Workflow**: The `patchbay-vm` workspace crate wraps simulations in a QEMU Linux VM (and also added an Apple container backend in PR `#7`), enabling macOS developers to run `patchbay-vm run ./sims/my-sim.toml` locally without maintaining bespoke Docker-in-Docker networking scripts ([`n0-computer/patchbay`](https://github.com/n0-computer/patchbay)).

## 3. Workspace Crates & Observability

`patchbay` is organized as a multi-crate Rust workspace with an embedded TypeScript/CSS devtools UI:

| Crate | Role | Key Capabilities |
| :--- | :--- | :--- |
| `patchbay` | Core Rust library | Async builder API (`Lab`, `Router`, `Device`, `Region`), unprivileged `init_userns`, `nftables` NAT/firewall, `tc` link impairment |
| `patchbay-runner` | TOML simulation CLI | Step-based simulation execution (`patchbay run ./sims/my-sim.toml`), process spawning, capture assertions, perf tables |
| `patchbay-server` | Embedded devtools HTTP server | Run discovery, Server-Sent Events (SSE), serves the 5-tab inspection UI (`patchbay serve /tmp/pb --open`) |
| `patchbay-vm` | macOS VM wrapper | Runs Linux-namespace simulations inside QEMU (or Apple container backend) from macOS |
| `patchbay-utils` | Shared utilities | Common helpers shared across core, CLI, and server crates |

Setting `PATCHBAY_OUTDIR=/tmp/pb` during `cargo test` writes timestamped run directories containing `events.jsonl`, `state.json`, `*.tracing.jsonl`, and `*.events.jsonl`. Any tracing event emitted under a target matching the `_events::` convention (for example, `tracing::info!(target: "myapp::_events::ConnectionEstablished", peer = %addr)`) is automatically extracted into the Devtools UI's **Timeline** tab alongside **Topology**, **Events**, **Logs**, and **Perf** views ([`n0-computer/patchbay`](https://github.com/n0-computer/patchbay)).

## 4. Network Topology, NAT, IPv6/NAT64 & Firewall Matrix

### Router Presets & Behavior-Based NAT Taxonomy

`RouterPreset` configures NAT, firewall, IP family support, and address pools in one call (`Home`, `Public`, `PublicV4`, `IspCgnat`, `IspCgnatSymmetric`, `IspV6`, `Corporate`, `Hotel`, `Cloud`), with individual builder methods overriding preset defaults ([`n0-computer/patchbay`](https://github.com/n0-computer/patchbay)).

| Layer | Supported Modes / Presets | Underlying Mechanism & Notes |
| :--- | :--- | :--- |
| **IPv4 NAT (`Nat`)** | `None`, `Open` (EIM + EIF), `Moderate` (EIM + APDF), `Strict` (EDM with random ports), `Custom` (`NatConfig::builder()`) | Implemented with `nftables`; models RFC 4787 mapping/filtering behavior and configurable timeouts |
| **IPv6 NAT (`NatV6Mode`)** | `None`, `Nptv6`, `Masquerade`, `Nat64` | `Nat64` provides IPv4 reachability for IPv6-only devices via `64:ff9b::/96` using a userspace SIIT header translator plus `nftables` masquerade |
| **IPv6 Provisioning & DAD** | `Ipv6ProvisioningMode::Static` (deterministic) vs. `RaDriven`; `Ipv6DadMode::Disabled` (default) vs. `Enabled` | `RaDriven` models RA/RS route updates via structured events rather than emitting raw ICMPv6 RA/RS packets on virtual links; per-interface snapshots expose both `ip6()` (global/ULA) and `ll6()` (`fe80::/10`) |
| **Firewalls (`FirewallConfig`)** | `BlockInbound` (RFC 6092 CE router), `Corporate` (TCP 80/443 + UDP 53), `CaptivePortal` (blocks non-web UDP), or custom builder | Controls both inbound and outbound traffic on router namespaces |
| **Link Conditions (`LinkCondition`)** | `LinkCondition::wifi()`, `LinkCondition::mobile_4g()`, or custom `.rate_kbit()`, `.loss_pct()`, `.latency_ms()` per `LinkDirection` | Backed by `tc netem` and `tc tbf`; Dec 2026 `main` (`#113`) adds in-order `netem`, deterministic lab seeds, `tc` errors, and queue stats |

### Dynamic Runtime Mutations for Mobile & Mesh Fault Injection

Unlike static container networks, `patchbay` mutates live topologies mid-connection so integration tests can assert recovery time and zero-drop/graceful failover:

- **Interface Roaming & Replugging**: `iface.replug(other_router.id())` moves a device's uplink to a new router/NAT; `dev.set_default_route("eth0")` switches active egress between dual-homed interfaces (e.g., `wlan0` behind `Home` NAT vs. `eth0` on `IspCgnat`).
- **Admin Down vs. Pulled Cable**: `iface.link_down()` / `link_up()` toggles interface administrative state, whereas `iface.carrier_down()` / `carrier_up()` simulates a physical cable pull where carrier drops while assigned IP addresses and routes remain intact—catching subtle socket-rebinding and netwatch bugs.
- **NAT Rebinding & State Flush**: `router.set_nat(Nat::Strict)` and `router.flush_nat_state()` force mid-session port rebinding to verify QUIC connection migration and hole-punch recovery.
- **Inter-Region Partitions**: `lab.add_region("eu")` / `lab.link_regions(&eu, &us, RegionLink::good(80))` introduces cross-continent RTT through per-region router namespaces, and `lab.break_region_link()` / `lab.restore_region_link()` injects clean WAN partitions ([`n0-computer/patchbay`](https://github.com/n0-computer/patchbay)).

## 5. Production Validation in `iroh` & `iroh-gossip`

`patchbay` is not a toy harness; `n0-computer` uses it to gate production releases of `iroh` and its protocol crates:

- **`iroh` Core Transport & Multipath**: `iroh v1.1.0` added `patchbay` relay connectivity tests (`#4434`, updating to `patchbay 0.7.0` in `#4445`), `iroh v1.5.0` added `patchbay` regression tests for `noq::SendStream::set_affinity` (`#4671`), and `iroh v1.6.0` bumped `patchbay` again (`#4737`) while hardening relay v3 and `noq` DoS defenses ([`n0-computer/iroh` Releases](https://github.com/n0-computer/iroh/releases); [Iroh 0.98.0 NAT Traversal](https://www.iroh.computer/blog/iroh-0-98-0-getting-back-to-traversing-nats)).
- **`iroh-gossip 0.102` Slow-Peer Backpressure**: Using a 10-node `patchbay` topology with mixed healthy and slow `1 Mbit/s` links publishing `1 KiB` messages for `60 s` (median of three runs), `n0` demonstrated that per-peer queue backpressure (`#185`) dropped healthy-node delivery latency from **`12 s` to `20 ms`** and lifted publisher throughput from **`30–75%`** to full send rate ([Iroh Gossip Road to 1.0](https://www.iroh.computer/blog/iroh-gossip-road-to-1-0)).

## 6. Comparison with Alternative Network Test Harnesses

| Harness | Isolation & Privileges | NAT / NAT64 / Firewall Fidelity | Speed & CI Ergonomics | Best Fit for `developing-today/code` |
| :--- | :--- | :--- | :--- | :--- |
| **`n0-computer/patchbay` (`v0.8.0`)** | Unprivileged Linux userns + netns (no `sudo` at runtime) | Built-in `nftables` EIM/EDM NAT, userspace SIIT NAT64 (`64:ff9b::/96`), RFC 6092/Corporate/CaptivePortal firewalls, `carrier_down` | Native `cargo test` async API; seconds per topology; auto-cleanup on `Drop`; 5-tab devtools UI | **Primary choice** for Rust `iroh`, `id`, `fleet`, and `iroh-gossip` NAT/roaming/relay integration tests |
| **Docker Compose + `tc` / `iptables`** | Requires Docker daemon / `NET_ADMIN` container privileges | Hand-rolled shell scripts; fragile NAT64 and symmetric-NAT emulation | Slower container startup, harder to drive fine-grained Rust async assertions or inspect per-node tracing timelines | Legacy multi-binary service orchestration when non-Rust containers dominate |
| **Containerlab / `clab`** | Privileged host / Docker / NOS images | Full vendor NOS routing stacks (BGP/EVPN/FRR) | Heavyweight for unit/PR CI; excels at L3 datacenter/homelab fabric modeling | Homelab/Talos/Cilium BGP fabric simulation rather than per-PR Rust P2P hole-punching tests |
| **In-process mock sockets (e.g., `turmoil`)** | Deterministic single-process simulated network | No real kernel UDP/QUIC/GSO/GRO, `netwatch`, or `nftables` NAT state | Ultra-fast, fully deterministic | Pure state-machine fuzzing (e.g., CRDT/Raft logic) where kernel socket behavior is out of scope |

## 7. Actionable Integration Blueprint for `developing-today/code` (`id`, `fleet`, `homelab`)

1. **Adopt `patchbay` (`>= 0.8.0`) as the P2P Integration Gate for `id` and `fleet`**:
   - Add an opt-in Linux `cargo test` integration suite (e.g., `--features patchbay-tests`) running a 4-scenario matrix on every transport or `iroh` upgrade:
     1. **`Home` (`Moderate`) ↔ `IspCgnatSymmetric` (`Strict`)** with an `iroh-relay` in `Public` to verify relay fallback and hole-punch upgrade.
     2. **`IspV6` (`Nat64`) ↔ `PublicV4`** to ensure `id` endpoints and DNS/Pkarr discovery work cleanly behind IPv6-only mobile carriers.
     3. **Dual-homed `wlan0` (`Home`) + `eth0` (`IspCgnat`) with `carrier_down()` / `set_default_route()`** to verify `iroh` multipath handoff and `Endpoint::network_change()` recovery without stalling active streams.
     4. **Multi-region `eu` ↔ `us` (`80 ms`) + `break_region_link()` / `restore_region_link()`** to validate `fleet` reconnection backoff and `iroh-gossip` / sync queue boundedness.
2. **Emit `_events::` Tracing Targets in `id` Transport Tests**: Instrument `id` connection upgrades, relay switches, and sync checkpoints with `tracing::info!(target: "id::_events::...", ...)` so failing CI runs can archive `$PATCHBAY_OUTDIR` as a build artifact and open directly in `patchbay serve` for timeline root-cause analysis.
3. **CI & Nix Considerations**: On Linux runners (Ubuntu 24.04+ or NixOS), ensure `tc` (`iproute2`) and `nft` (`nftables`) are in the devShell/CI image and `kernel.apparmor_restrict_unprivileged_userns=0` is configured where AppArmor restricts unprivileged userns. Pin `patchbay` once the Dec 2026 `rustix` (`#112`) and deterministic-seed `netem` (`#113`) changes cut `v0.9.0` (or track `v0.8.0` until then).
4. **Watch Known Gaps**: `Ipv6ProvisioningMode::RaDriven` models RA/RS via structured events rather than raw ICMPv6 packets, so low-level kernel SLAAC/ICMPv6 packet tests still require a full VM; and `patchbay-vm` is required for macOS contributors who want to run the same suite locally.

## 8. Related Research Catalog Entries

- [`iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md`](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)
- [`iroh-ffi-uniffi-bindings-v1-to-v2-kotlin-android-swift-python-and-nodejs-for-id-2026.md`](./iroh-ffi-uniffi-bindings-v1-to-v2-kotlin-android-swift-python-and-nodejs-for-id-2026.md)
- [`iroh-1-0-june-2026-wire-api-stability-qnt-nat-traversal-and-modular-protocols-2026.md`](./iroh-1-0-june-2026-wire-api-stability-qnt-nat-traversal-and-modular-protocols-2026.md)
- [`rfc-10069-multiple-paths-for-quic-2026-path-ids-per-path-pn-spaces-96bit-aead-nonces-and-mobile-handoff-for-id-and-iroh-2026.md`](./rfc-10069-multiple-paths-for-quic-2026-path-ids-per-path-pn-spaces-96bit-aead-nonces-and-mobile-handoff-for-id-and-iroh-2026.md)
- [`starter-rfc-10069-multipath-quic-path-status-and-iroh-wifi-cellular-handoff-for-id-2026.md`](./starter-rfc-10069-multipath-quic-path-status-and-iroh-wifi-cellular-handoff-for-id-2026.md)
- [`iroh-modular-stack-gossip-0103-blobs-0105-vs-035-docs-redb-and-blake3-189-production-gate-2026.md`](./iroh-modular-stack-gossip-0103-blobs-0105-vs-035-docs-redb-and-blake3-189-production-gate-2026.md)
