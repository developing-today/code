# Starter: IPFS Kubo Optimistic Provide and Service Worker Gateways vs. Iroh Blobs (`2026`)

- **Tier**: `r1` (Starter / Runbook Seed)
- **Lane**: `decentralization-and-protocols` (Lane 2, Batch 048)
- **Date**: `2026-12-23`
- **Tracking**: `Refs #20785`
- **Deep Dive (`r2`)**: [IPFS Kubo (`v0.39.0`–`v0.43.1`) Deep Dive](./ipfs-kubo-039-to-0431-2025-2026-optimistic-provide-ipip-0499-service-worker-gateways-and-post-shipyard-stewardship-2026.md)

## When to Use This Pattern

Reference this guide when choosing between **IPFS Kubo `0.43.1` / Helia** (public content-addressed web distribution) and **`iroh-blobs 1.0`** (private/team BLAKE3 P2P sync) for `id`, `fleet`, or Cloudflare-hosted assets.

## Architecture Checklist

1. **Use `iroh-blobs` for low-latency private sync**: Avoid public Amino DHT churn spikes (like Oct 2026's 10s→24s classic publish jump) by using direct Iroh EndpointIDs + BLAKE3 Bao streaming verification ([Iroh Blobs](./iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md)).
2. **Pin Kubo `>= 0.39.0` (`0.43.1` current) if publishing to public IPFS**: Ensures **Optimistic Provide** (~0.7s average publish) and **IPIP-0499** deterministic CIDs are active; pair with IPNI/delegated HTTP routing (`Someguy`) for predictable lookups.
3. **Adopt Service Worker trustless verification**: Serve verified CAR/BLAKE3 blobs from Cloudflare R2 and verify hashes inside a browser Service Worker to achieve 150–250 ms edge cache-hit TTFB without trusting any centralized gateway.
