# Track F (F934-F936): Group Key Management Using IKEv2 (G-IKEv2) (RFC 9838)

- **Batch**: `21513-b706` (`offset-producer-seat`)
- **Primary Source**: [RFC 9838](https://www.rfc-editor.org/info/rfc9838/) (_Group Key Management Using the Internet Key Exchange Protocol Version 2 (IKEv2)_, Proposed Standard, November 2025, IETF IPSECME; V. Smyslov, B. Weis; obsoletes RFC 6407)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## F934: Protocol Architecture, Exchanges, and Payloads

RFC 9838 specifies **G-IKEv2**, replacing IKEv1-based GDOI (RFC 6407) to distribute IPsec Group Security Associations (GSAs: multicast Data-Security SAs for AH/ESP and Rekey SAs for `GIKE_UPDATE`) from a Group Controller/Key Server (GCKS) to authorized Group Members (GMs) over UDP ports 500/4500/848 or TCP (RFC 9329):

- **Four Exchange Types**: `GSA_AUTH` (39, initial registration after `IKE_SA_INIT` and optional `IKE_INTERMEDIATE`), `GSA_REGISTRATION` (40, subsequent group joins/error reports over an established IKE SA), `GSA_REKEY` (41, one-way multicast pseudo-exchange using a 16-octet Rekey SA SPI across IKE header SPIi+SPIr), and `GSA_INBAND_REKEY` (42, reliable unicast rekey over the registration IKE SA).
- **New/Updated Payloads and Protocol ID**: `IDg` (Payload Type 50, Group Identification; `ID_KEY_ID` mandatory), `GSA` (51, Group Security Association carrying Group SA and Group-Wide policies), `KD` (52, Key Download carrying Group Key Bags and unicast-only Member Key Bags), `SAg` (33, GM-supported transforms, SPI size 0), and Security Protocol Identifier `6` (`GIKE_UPDATE`, 16-octet SPI).
- **Notify Types**: Errors `INVALID_GROUP_ID` (45), `AUTHORIZATION_FAILED` (46), `REGISTRATION_FAILED` (49); status `GROUP_SENDER` (16429, 4-octet big-endian requested Sender-ID count).

## F935: Cryptographic Controls, Key Wrapping, and Multicast Safety

- **Key Wrapping (Transform Type 13, KWA)**: Symmetric keys are never sent in the clear; all keys use wrapped format `(4B Key ID, 4B KWK ID, Encrypted Key)` with `KW_5649_128` (1), `KW_5649_192` (2), `KW_5649_256` (3), or `KW_ARX` (4). Default KWK for unicast IKE SA is `GSK_w = prf+(SK_d, "Key Wrap for G-IKEv2")`; Rekey SA keys split deterministically as `GSK_e | GSK_a | GSK_w = KEYMAT`.
- **GCKS Rekey Authentication (Transform Type 14, GCAUTH)**: Supports `Implicit` (1, not recommended when source origin auth is needed) and `Digital Signature` (2, with Transform Attribute `18` `Signature Algorithm Identifier` and `AUTH_KEY` DER `SubjectPublicKeyInfo`). Signatures cover `A | P` (adjusted header + plaintext inner payloads) prior to IKE fragmentation (RFC 7383, PMTU disabled on multicast).
- **Counter-Mode Sender-IDs and Replay Semantics**: For multi-sender counter-mode ciphers (AES-GCM/CCM/CTR, ChaCha20-Poly1305), the GCKS allocates disjoint sequential Sender-IDs via `GM_SENDER_ID` and `GWP_SENDER_ID_BITS` (RFC 6054), excluding all GMs via zero-SPI `GIKE_UPDATE` Delete before counter exhaustion. Extended Sequence Numbers (`Partially Transmitted 64-bit Sequential Numbers`) MUST NOT be used on multicast SAs; multi-sender SAs MUST use new SN Transform ID `2` (`32-bit Unspecified Numbers`, extending RFC 9827), and implicit-IV transforms (RFC 8750) or AGGFRAG (RFC 9347) are forbidden for multi-sender multicast.

## F936: Forward Access Control (LKH) and Post-Quantum Integration

- **LKH Key Path Execution**: GMs maintain a Working Key Path of intermediate `WRAP_KEY` entries and resolve `SA_KEY` attributes without knowing the GCKS tree policy. To preserve forward access control on member exclusion, new TEKs MUST NOT ride in the same `GSA_REKEY` message that rotates the KEK.
- **Post-Quantum Caution**: While RFC 8784 PPKs protect `GSK_w` (via `SK_d`), group policy in the initial `GSA_AUTH` exchange remains exposed to store-now-decrypt-later attacks unless paired with initial-SA PPK protection such as RFC 9867.

## Fleet Schedule & CI Cross-Reference

- Canonical schedule registry: [`doc/fleet-schedule-registry.md`](../../../fleet-schedule-registry.md) (Surface 4 GitHub Actions schedules L801–L922 audited at `70c9a1b9d419`: 107/107 top-level `on.schedule` workflows matched across 202 `.github/workflows/*.yml` files, including [`id-mark-assets.yml`](../../../../.github/workflows/id-mark-assets.yml) at L920 and [`tofu-cloudflare.yml`](../../../../.github/workflows/tofu-cloudflare.yml) at L921).
- Scheduled repository checks covering living documentation and book builds: [`drift-census.yml`](../../../../.github/workflows/drift-census.yml) (`name: drift census`, cron `17 8 * * *` UTC, `workflow_dispatch`) and [`code-book-docs.yml`](../../../../.github/workflows/code-book-docs.yml) (`name: code book docs`, `push` to `main`, cron `17 7 * * *` UTC, `workflow_dispatch`).
