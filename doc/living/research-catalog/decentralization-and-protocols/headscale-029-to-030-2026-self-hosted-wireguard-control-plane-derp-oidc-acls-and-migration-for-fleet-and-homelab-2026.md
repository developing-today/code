# Headscale v0.29 to v0.30-beta.1 (2026): Self-Hosted Tailscale Control Plane, Native Tailscale API, Post-Quantum OIDC/WireGuard Interop, and Strict Migration for `fleet` and Homelab

- **Lane**: Research Library Lane 2 — Decentralization & Protocols
- **Batch**: `research-library-lane2-b086-v1`
- **Researched**: 2026-12-25
- **Status**: Active reference (grounded in Headscale `v0.29.0`–`v0.29.9` stable and `v0.30.0-beta.1`, both tagged December 22, 2026)
- **Primary Sources**:
  - [Headscale GitHub Releases (`v0.29.0` → `v0.29.9` & `v0.30.0-beta.1`)](https://github.com/juanfont/headscale/releases)
  - [Headscale `CHANGELOG.md`](https://github.com/juanfont/headscale/blob/main/CHANGELOG.md)
  - [Headscale Documentation: Configuration Reference (SQLite vs. PostgreSQL, `check all`)](http://headscale.net/development/ref/configuration/)
  - [Headscale Documentation: Policy (Grants, ACLs, Autogroups, Limitations)](https://headscale.net/stable/ref/policy/)
  - [Headscale v0.29.0 Release Notes Archive (Jun 17, 2026)](https://sysadmin.libhunt.com/headscale-changelog/0.29.0)
  - [Headscale 0.30 Beta Dry-Run Config Migration Analysis (Dec 24, 2026)](https://dev.to/ricco020/headscale-030-beta-the-0299-example-config-fails-the-new-check-with-15-removed-keys-5f12)

---

## Executive Summary

**Headscale** (BSD-3-Clause, Go) is the open-source, self-hosted reimplementation of Tailscale's proprietary coordination/control server, allowing unmodified official Tailscale clients (Linux, macOS, Windows, Android, iOS, tvOS, `tsnet`, and JS/WASM) to form a WireGuard + DERP mesh without relying on Tailscale Inc.'s SaaS control plane. Across the second half of 2026 (`v0.29.0` in June through **`v0.29.9` stable** and **`v0.30.0-beta.1`**, both released December 22, 2026), Headscale crossed four major architectural milestones:

1. **Native Tailscale API & OAuth Clients (`v0.30.0-beta.1`)**: Headscale now implements the official Tailscale HTTP API directly—allowing the upstream **Tailscale Terraform provider** and **Tailscale Kubernetes Operator** to target Headscale unmodified—alongside scoped **OAuth clients** (for containers, `tsnet`, and GitHub Actions), native `tailscale cert` / `tailscale serve` HTTPS, administrator device approval, and remote client update triggers.
2. **Post-Quantum Readiness (`v0.29.8`, `v0.29.9`, `v0.30.0-beta.1`)**: Fixed per-peer capability version (`CapVer`) propagation (`#3724`) so Tailscale `v1.106+` clients negotiating **hybrid post-quantum WireGuard handshakes** interoperate cleanly with older peers, and added **ML-DSA-44 / ML-DSA-65 / ML-DSA-87** verification for OIDC ID tokens (`#3699`, `#3914`, built with Go `1.27.5+`).
3. **Policy Grants, HA Router Probing & Security Hardening (`v0.29.0`–`v0.29.7`)**: Added **Tailscale Grants** (`#2180`, `via` routing, `app` grants, `nodeAttrs`, `sshTests`), active Noise-channel **HA subnet router health probing** (`probe_interval: 10s`, `#3194`), `/ts2021` WebSocket `GET` support for JS/WASM clients (`#3359`), and a comprehensive security release (`v0.29.7`, Oct 30, 2026) addressing 12 Anthropic `oss-scanner` findings (`ANT-2026-*`, `#3603`) and the Tailworm SSH advisory (`Tailscale v1.104.4+`).
4. **Strict Typed Config, New CLI & Irreversible Upgrade Gate (`v0.30.0-beta.1`)**: Removes gRPC immediately (and `/api/v1` in `0.33`), replaces all legacy CLI subcommands/flags with zero deprecation period, enforces strict config typing (the stock `0.29.9` example config fails `headscale check all` with **15 removed keys**), locks CLI/server to matching major.minor versions, and enforces a one-way DB migration requiring `0.29.x` and Tailscale clients `>= v1.86.0`.

---

## Architecture & 2026 Evolution

### Control Plane vs. Data Plane Separation

Headscale implements only the **coordination plane** (`/ts2021` Noise control channel, MagicDNS distribution, policy compilation, DERP map distribution, and OIDC/pre-auth key registration). All actual packet forwarding occurs peer-to-peer over **WireGuard** (or falls back to DERP relays over HTTPS/TLS when NAT traversal fails):

- **Database backend**: Headscale's own configuration reference explicitly recommends **SQLite** and classifies **PostgreSQL as supported for legacy deployments only**—making Headscale naturally lightweight (and pairable with Litestream LTX backups for homelab durability).
- **Zero-trust / Noise control channel**: Clients authenticate over Tailscale's Noise-encrypted `/ts2021` HTTP upgrade. In `v0.29.2` (`#3359`), Headscale fixed `/ts2021` rejecting WebSocket `GET` upgrades with `405`, unlocking browser/WASM Tailscale control clients; in `v0.29.7` (`#3603`, `#3623`), Headscale stopped exposing metrics to unregistered Noise clients and closed stalled request bodies or idle Noise tunnels after `30s`.
- **Active HA Subnet Router Probing (`v0.29.0`, `#3194`)**: When two or more nodes advertise the same subnet prefix, Headscale periodically probes routers over the Noise control channel (`node.routes.ha.probe_interval: 10s`, `probe_timeout: 5s`) and fails over to a healthy standby if the primary becomes a "zombie connected" router (control session alive, data-plane forwarding dead).

### Policy Engine: From Legacy ACLs to Grants (`v0.29.0+`)

- **Grants (`#2180`)**: Headscale supports both legacy `acls` and modern `grants` in HuJSON policy files (recommending `grants` as `acls` no longer receive new features). Grants express IP filtering (`ip`), application-level permissions (`app`, e.g., Taildrive / peer relay), and traffic steering (`via`) through tagged subnet routers or exit nodes.
- **Safer Wildcards**: Starting in `v0.29.0`, `*` matches only nodes inside the tailnet; matching external/internet IPs requires explicit CIDRs or `autogroup:danger-all`.
- **Policy Tests & `sshTests`**: Policies can embed assertions and `sshTests` that reject invalid policy writes before activation. Note a critical footgun: **if a policy file omits both `acls` and `grants`, Headscale defaults to allow-all**; an explicit `"grants": []` is required for default-deny.
- **Known Policy Gaps (vs. Tailscale SaaS)**: Device postures (`postures` / `srcPosture`) and IP sets are still unsupported, and only a subset of Autogroups are implemented.

### Major 2026 Release Arc (`v0.29.0` → `v0.30.0-beta.1`)

| Release                 | Date         | Key Engineering & Security Changes                                                                                                                                                                                                                      |
| :---------------------- | :----------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`v0.29.0`**           | Jun 17, 2026 | Tailscale Grants (`via`, `app`), `nodeAttrs`, `sshTests`, active HA subnet router probing (`10s`), `autogroup:danger-all`.                                                                                                                              |
| **`v0.29.2`**           | Jul 1, 2026  | Policy `RLock` concurrency fix eliminating reconnect-storm EOF loops (`#3358`); `/ts2021` WebSocket `GET` support for JS/WASM clients (`#3359`).                                                                                                        |
| **`v0.29.4`–`v0.29.5`** | Sep–Oct 2026 | Incremental map deltas (fixing Android peer-list crashes `#3459` and ghost deleted peers `#3492`/`#3527`), reload-safe OIDC confirmation URLs (`#3448`), ACME `badNonce` fix (`#3461`), `logtail.enabled: false` enforcement (`#3522`).                 |
| **`v0.29.6`**           | Oct 24, 2026 | Go `1.27.3` eMudhra CA chain rejection (`CVE-2026-111943`), O(N) peer-map compilation speedup (`#3556`).                                                                                                                                                |
| **`v0.29.7`**           | Oct 30, 2026 | Security release fixing 12 Anthropic `oss-scanner` findings (`ANT-2026-*`, `#3603`), Tailworm SSH forwarding hardening (`Tailscale v1.104.4+`), `64 KiB` pending-reg / `256` endpoint / `4096` route caps, 30s idle Noise timeout.                      |
| **`v0.29.8`**           | Nov 2026     | Per-peer `CapVer` propagation (`#3724`) fixing hybrid PQ WireGuard handshakes between Tailscale `v1.106+` and older clients.                                                                                                                            |
| **`v0.29.9`**           | Dec 22, 2026 | Go `1.27.5` (`net/http`, `encoding/json`, `mime` fixes) + **ML-DSA-44/65/87** OIDC ID token verification (`#3914`).                                                                                                                                     |
| **`v0.30.0-beta.1`**    | Dec 22, 2026 | Official **Tailscale API** (unmodified Terraform provider & K8s operator), **OAuth clients**, `tailscale cert`/`serve`, strict typed config (`headscale check all`), new positional CLI + `generate nixos-options`, gRPC removed, min client `v1.86.0`. |

---

## Trade-Offs, Failure Modes & Mesh Comparison

| Dimension                   | Headscale `v0.29.9` / `v0.30-beta`                                             | Slack Nebula `v1.12`                       | Yggdrasil `v0.5.15`                       | Iroh `v1.7` (QUIC P2P)                     |
| :-------------------------- | :----------------------------------------------------------------------------- | :----------------------------------------- | :---------------------------------------- | :----------------------------------------- |
| **Layer & Scope**           | L3 IPv4/IPv6 VPN mesh (WireGuard + DERP)                                       | L3 IPv4/IPv6 overlay (Noise + Lighthouses) | L3 IPv6-only encrypted mesh (Ironwood)    | L4/L5 app-level QUIC streams/datagrams     |
| **Control Plane**           | Centralized self-hosted server (SQLite)                                        | Offline CA certs + Lighthouse discovery    | Fully decentralized spanning-tree routing | Decentralized relays + Pkarr/DHT/mDNS      |
| **Post-Quantum (Dec 2026)** | Hybrid PQ WireGuard (`v1.106+` clients) + ML-DSA OIDC (`v0.29.9+`)             | ML-KEM PQ handshakes (`v1.12`)             | Classical Ed25519/Curve25519              | Hybrid `X25519MLKEM768` (`iroh 1.7`)       |
| **K8s / Terraform / Nix**   | Native Tailscale K8s Operator & Terraform (`0.30+`) + `generate nixos-options` | Manual / community operators               | Manual / NixOS module                     | Rust library / `iroh-ffi`                  |
| **Browser / Wasm & Mobile** | Official Android/iOS/tvOS apps + JS/WASM `/ts2021` (`0.29.2+`)                 | Mobile apps; no browser Wasm               | Mobile apps; no browser Wasm              | First-class Rust/Wasm + UniFFI Android/iOS |

### Critical `v0.29` → `v0.30` Upgrade Hazards & Failure Modes

1. **One-way DB migration & strict config rejection**: `v0.30` upgrades _only_ from `v0.29.x` and cannot be rolled back. Always place the `0.30` binary alongside `0.29.9` and run `./headscale check all /etc/headscale/config.yaml` first—any unknown or removed key (15 keys in the stock `0.29.9` example config) or invalid extra DNS record (`#3901`) now prevents startup.
2. **Hard IP prefix enforcement**: `v0.30` refuses to start if any registered node holds an IP outside `100.64.0.0/10` or `fd7a:115c:a1e0::/48`.
3. **Automation breakage**: Container healthchecks must switch from `headscale health` to `headscale debug health`; scripts deleting keys/rejecting auth now require `--force`; gRPC is removed immediately (`/api/v1` removed in `0.33`); and CLI/server major.minor versions must match strictly.
4. **Tailscale client floor & SSH forwarding**: `v0.30` raises the minimum client floor to `v1.86.0`, and security parity with `v0.29.7` requires upgrading node `tailscaled` binaries to `v1.104.4+` (or setting `TS_SSH_DISABLE_FORWARDING=1`)—upgrading Headscale alone does not patch `tailscaled`.

---

## Concrete Relevance to `developing-today/code` (`fleet`, Homelab & Nix)

1. **`fleet` & Talos Kubernetes Operator without SaaS Lock-In**: Once Headscale `v0.30` reaches stable, its native Tailscale API and OAuth clients allow running the **upstream Tailscale Kubernetes Operator** and **Terraform/OpenTofu provider** directly against a self-hosted Headscale instance on our Threadripper homelab or Cloudflare-fronted VPS—removing custom Headscale glue scripts.
2. **NixOS & Reproducible Config**: `headscale generate nixos-options` and `headscale check all` in `v0.30` fit cleanly into Nix flake CI checks, catching schema drift before deploying control-plane updates.
3. **Clear Boundary vs. `id` (Iroh)**: Keep **Headscale** strictly for **L3 operator/infrastructure mesh** (`fleet` nodes, homelab hosts, Kubernetes ingress, SSH/admin access) where unmodified Tailscale mobile/desktop VPN clients and `tailscale serve` HTTPS shine, while keeping **Iroh** for **L4/L5 application-level P2P sync inside `id`** (where end users cannot install a system VPN or depend on a central control server).

---

## Related Research Catalog Entries

- [Slack Nebula 1.9.7–1.12.0: TUN UDP Offloads, FIPS 140-3, and Dec 2026 PQ ML-KEM (2026)](./slack-nebula-197-to-1120-tun-udp-offloads-fips140-3-and-dec-2026-pq-mlkem-2026.md) — Compares Nebula's certificate-based Lighthouse mesh against Headscale's centralized WireGuard control plane.
- [Yggdrasil 0.5.15: Ironwood IPv6 Mesh Routing, QUIC SNI, and Security Hardening (2026)](./yggdrasil-0515-ironwood-ipv6-mesh-routing-quic-sni-and-security-hardening-2026.md) — Contrasts Headscale's coordinated tailnet with Yggdrasil's fully decentralized IPv6 overlay.
- [Slack Nebula 1.12 vs. Yggdrasil and Headscale for Homelab & `fleet` (Starter)](./slack-nebula-112-vs-yggdrasil-and-headscale-for-homelab-and-fleet-starter.md) — Decision matrix starter now backed by this full Headscale `v0.29`–`v0.30` reference.
- [Iroh 1.5–1.7: Post-Quantum `X25519MLKEM768`, Relay v3, and `noq` Hardening (2026)](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md) — Defines the L4/L5 app-level P2P layer complementary to Headscale's L3 infra VPN.
- [Noise Protocol, `snow` Rust, and PQNoise ML-KEM (2026)](./noise-protocol-snow-rust-and-pqnoise-ml-kem-2026.md) — Underlying Noise handshake cryptography shared by WireGuard/Headscale `/ts2021` control channels and modern P2P protocols.
