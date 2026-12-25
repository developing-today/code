---
slug: atproto-self-hosted-pds-credible-exit-car
title: "Self-Hosting an ATProto PDS & Credible Exit via did:plc Rotation Keys + .car Backups"
category: protocols-standards
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - at-protocol-mst-did-plc-sync-11-pds-2026.md
---

# Self-Hosting an ATProto PDS & Credible Exit via `did:plc` Rotation Keys + `.car` Backups

## Starter Summary

Explores operational patterns for running a single-user or homelab [ATProto PDS](at-protocol-mst-did-plc-sync-11-pds-2026.md) on NixOS, installing an offline user-held **`did:plc` rotation key** (72-hour override), and automating verified `.car` repository snapshots.

## Key Questions for `r2` Promotion

1. **NixOS PDS Packaging & Backup**: Document resource usage, reverse-proxy/TLS requirements, and automated `.car` backup verification on homelab nodes.
2. **Key Custody**: Specify hardware-key / offline-key rotation workflows so a compromised PDS host cannot hijack identity.

## Primary Citations

- [Safeguard.sh — Self-Hosting a Bluesky PDS (Oct 24, 2026)](https://safeguard.sh/resources/blog/at-protocol-explained-self-hosting-a-bluesky-personal-data-server-pds)
