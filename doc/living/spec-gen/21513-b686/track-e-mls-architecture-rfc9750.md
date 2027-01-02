# Track E (E907-E909): The Messaging Layer Security (MLS) Architecture (RFC 9750)

- Batch: `21513-b686` (`primary-producer-seat`)
- Continuation Target: `developing-today/code #21513` (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- Primary Source: [RFC 9750: The Messaging Layer Security (MLS) Architecture](https://www.rfc-editor.org/info/rfc9750/) (B. Beurdouche, E. Rescorla, E. Omara, S. Inguva, A. Duric, IETF MLS WG, April 2025, Informational; companion to RFC 9420)

## 1. E907: Authentication Service (AS) and Delivery Service (DS) Boundaries

RFC 9750 defines the deployment architecture surrounding the MLS protocol (RFC 9420) using two abstract infrastructure components:

- **Authentication Service (AS)**: Issues and verifies credentials binding application-layer user identities to MLS signature public keys, enforces client equivalence rules, and optionally integrates Key Transparency logs to detect equivocation.
- **Delivery Service (DS)**: Operates both as a **KeyPackage directory** (storing and distributing clients' pre-published KeyPackages) and as a **message router/sequencer** delivering Proposals, Commits, Welcome messages, and application ciphertexts.
- **Single-Use KeyPackages (Section 5.1)**: KeyPackages are single-use; clients MUST delete the `init_key` private key immediately after decrypting a Welcome message to preserve Forward Secrecy (FS). Applications MUST minimize reliance on "last resort" KeyPackages and rotate/update leaf keys immediately after a last-resort KeyPackage is consumed.

## 2. E908: Commit Ordering, Desynchronization, and Access Control Uniformity

- **Consistent vs. Eventually Consistent DS (Sections 5.2-5.3)**:
  - A **Strongly Consistent DS** enforces linear Commit ordering and deterministic tie-breaking per epoch.
  - An **Eventually Consistent DS** requires either delay-and-tie-break or fork-and-revert semantics with bounded historical state retention (balancing recovery against FS degradation).
- **External Join Downgrade Warning**: Naive auto-rejoin via External Join upon encountering an invalid Commit enables a malicious DS to downgrade Post-Compromise Security (PCS) by serving stale or corrupted `GroupInfo` objects.
- **Uniform Client-Side ACLs (Sections 6-7)**: MLS has no built-in access control lists. When handshake messages are encrypted as `PrivateMessage`, every group member MUST enforce strictly identical client-side ACL rules; divergent ACL evaluations cause permanent group state forks.
- **Cross-Group PCS & State Recovery**: PCS healing in one MLS group does not automatically heal parallel groups unless linked via exported Pre-Shared Keys (PSKs). State-loss recovery relies on group rejoin combined with exported PSKs. Interoperating clients MUST align KeyPackage maximum lifetimes, resumption PSK retention windows, out-of-order ratchet window/step caps, and buffering limits.

## 3. E909: Transport Hardening, Key Isolation, and Same-Epoch Replay Defense

- **Transport Security (Section 8)**: MLS traffic MUST run over TLS 1.3 or QUIC; transport encryption is mandatory when handshake messages are sent as unencrypted `PublicMessage` frames.
- **Authenticated Metadata & Key Isolation**: Applications SHOULD place authenticated application metadata in `PrivateMessage` `authenticated_data` (AAD) and isolate signature and HPKE private keys inside HSMs or secure enclaves.
- **Liveness & Idle Eviction**: Applications MUST mandate periodic leaf key updates and evict persistently idle clients so stale leaf secrets do not stall group-wide FS and PCS guarantees.
- **Insider Same-Epoch Replay Gap (Section 8.6)**: MLS does NOT prevent same-epoch insider replay of `PrivateMessage` (because the signature does not cover `generation`) or `PublicMessage`. Applications requiring replay protection MUST embed a signed unique counter or message identifier in the application payload or `authenticated_data`.

## 4. Conformance Checklist

1. Delete `init_key` private material immediately upon Welcome decryption; trigger immediate leaf key update if a last-resort KeyPackage is used.
2. Guard External Join recovery against malicious DS `GroupInfo` downgrade attacks.
3. Enforce deterministic, versioned client-side ACL policies across all clients when using encrypted `PrivateMessage` handshakes.
4. Include an application-layer signed monotonic counter or nonce in payload or `authenticated_data` to mitigate Section 8.6 same-epoch insider replay.

## Fleet Schedule Registry Cross-Reference

- Registry: [`doc/fleet-schedule-registry.md`](../../../fleet-schedule-registry.md) (canonical inventory of scheduled jobs and verification commands; re-verified at `base_sha` `e8e2584ded01b34c444bf7a4500ff4500fe2d964`, `2027-01-02T16:24:00Z`).
- Verification section: `## Verification` now spans `L66–L355` (original seeded slice `#1` at `L66-L297`, `sha256[:12]=0b9b2f0e7400`).
- Surface 4 parity check (`L792–L912`): `105/106` live top-level `on.schedule` workflows registered across `202` `.github/workflows/*.yml` files (Surface 4 heading still reads `98 entries`; [`tofu-cloudflare.yml`](../../../../.github/workflows/tofu-cloudflare.yml) `23 9 * * *` UTC is unregistered).
- Scope note: Strictly additive doc cross-reference tying MLS KeyPackage/DS hygiene documentation to the fleet schedule registry verification contract (`Refs #8805`, `Refs #20785`, `Refs #21513`).
