---
slug: ipfs-kubo-035-to-039-trustless-http-car-sweep-provider-2026
title: "IPFS Kubo 0.35–0.39 & Boxo/Rainbow/Helia (2025–2026): Trustless HTTP Gateways (CAR/raw), 20–40x Onboarding & Sweep Provider"
category: protocols-standards
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - dasl-dcbor42-rasl-content-addressing.md
  - ../crosscutting/latency-ladder.md
---

# IPFS `Kubo 0.35`–`0.39` & `Boxo`/`Rainbow`/`Helia` (2025–2026): Trustless HTTP Gateways (`CAR`/raw), 20–40x Onboarding & Sweep Provider

## Summary

Across **`Kubo 0.35` through `0.39`** (2025–2026), the IPFS stack pivoted decisively from Bitswap-only P2P transfers toward **Trustless HTTP Retrieval (`application/vnd.ipld.raw` and `.car`)** backed by CDNs and browser Service Workers, while fixing two historical operational pain points: online `ipfs add` sped up **20–40x** (10 GiB in ~30s vs. ~30m) and **`Kubo 0.39`** enabled the **Sweep Provider + Optimistic Provide** by default for 2x to `>10x` faster CID announcements.

## Architecture & Evolution

- **Trustless HTTP Retrieval Across the Stack**:
  - `Kubo 0.35` (opt-in HTTP retrieval), `Rainbow v1.12`/`v1.13` (high-performance gateway), `Helia 5.4.1` (`@helia/verified-fetch`), `Someguy v0.9.1` (delegated routing probing HTTP endpoints), and the **Service Worker Gateway (`inbrowser.link`)** all serve verifiable raw blocks and `.car` archives over standard HTTP—cutting hosting costs and unlocking normal CDN caching without trusting the gateway.
- **`Kubo 0.35` -> `0.39` Performance & Ergonomics**:
  - **20–40x Data Onboarding (`Kubo 0.35`, May 21, 2025)**: Reworked `Boxo` provider-queue handling so online `ipfs add` of a 10 GiB dataset dropped from ~30 minutes to ~30 seconds without stopping the daemon.
  - **Sweep Provider + Optimistic Provide (`Kubo 0.39` default)**: Speeds up immediate root CID announcement (`2x` to `>10x`) while batching scheduled reprovides cleanly; automatic directory sharding (`> 256 KB` block threshold) replaced legacy manual sharding flags.
- **Strict Content-Addressing Profiles**:
  - **[`DASL`](dasl-dcbor42-rasl-content-addressing.md)** (`CID` + `dCBOR42` strict subsets, `MASL` metadata, `RASL` HTTP retrieval) and **`IPIP-499` CID Profiles** reduce CID fragmentation across implementations.

## Design Trade-Offs & Failure Modes

- **Experimental Filestore / HTTP-RPC Risk**: Enabling Kubo's experimental filestore or exposing `/v0/add` HTTP RPC without `API.Authorizations` grants callers read access to the daemon's local filesystem—never expose Kubo RPC beyond localhost without strict auth.
- **DHT Version Splits**: Changing DHT pubsub keys (e.g., IPNS pubsub `0.4` vs `0.5`) can partition peers across versions during upgrades.

## Cross-Platform, Wasm & Android Implications

- Trustless `.car`/raw HTTP retrieval lets browser Service Workers, Cloudflare Workers/R2, Rust clients, and Android apps verify content-addressed blobs over plain HTTPS/HTTP3 without running a heavy libp2p DHT daemon on mobile.

## Concrete Relevance to `developing-today/code`

- **Cloudflare R2 Nix Cache & Content-Addressed Distribution**: Serving immutable content-addressed artifacts (Nix NARs, ROC Arcade assets, `.car` snapshots) via **Trustless HTTP (`.car`/raw + BLAKE3/CID verification)** gives us Cloudflare CDN speed with cryptographic end-to-end verification and zero gateway trust.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Kubo 0.35.0` (`2025-05-21`) 20–40x `ipfs add` speedup (10 GiB ~30m -> ~30s), opt-in HTTP retrieval across `Kubo 0.35`/`Rainbow v1.12`/`Helia 5.4.1`/`Someguy v0.9.1`, `Kubo 0.39` default Sweep Provider + Optimistic Provide (`2x` to `>10x`), `256 KB` autosharding, `DASL`/`IPIP-499`, and filestore/RPC security warnings are verified from `blog.ipfs.tech` and `github.com/ipfs/kubo`.

## Primary Citations

- [IPFS Blog — Newsletter 205: Trustless HTTP, Kubo `0.35` 20–40x Speedup, `DASL` & `IPIP-499` (May 23, 2025)](https://blog.ipfs.tech/newsletter-205/)
- [GitHub — `ipfs/kubo`: `docs/experimental-features.md` (`Kubo 0.39` Sweep Provider, Autosharding & Trustless Gateway)](https://github.com/ipfs/kubo/blob/master/docs/experimental-features.md)
- [Chain Release Info — `ipfs/kubo v0.35.0` Release Notes (May 21, 2025)](https://chainrelease.info/chains/ipfs~kubo/releases/17)
