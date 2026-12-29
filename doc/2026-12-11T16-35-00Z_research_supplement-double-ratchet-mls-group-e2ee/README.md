# Research Supplement: Double Ratchet, RFC 9420 MLS, and TreeKEM Group E2EE (Track E: E28-E30)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track E (E28 Signal Double Ratchet forward and post-compromise security, E29 RFC 9420 MLS TreeKEM O(log N) group key agreement, E30 OpenMLS Rust integration and epoch key export)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

Shared ID spaces with dozens or thousands of members need end-to-end encryption that handles asynchronous joins, device removals, and key rotation efficiently:

1. How does the Signal Double Ratchet achieve both forward secrecy and post-compromise security for 1-to-1 sessions, and why does pairwise fan-out break down for large groups?
2. How does RFC 9420 Messaging Layer Security (MLS) scale group key updates and member eviction to O(log N) communication using TreeKEM?
3. How can Rust applications use OpenMLS epoch exporters to encrypt collaborative CRDT or journal sync streams rather than only chat messages?

## 2. Primary Source Findings

### 2.1 Signal Double Ratchet (E28)

The Signal Double Ratchet combines a symmetric-key KDF ratchet (advancing per message for forward secrecy) with an asymmetric Diffie-Hellman ratchet (advancing per round trip for post-compromise security / self-healing) (see [Signal Double Ratchet Specification](https://signal.org/docs/specifications/doubleratchet/)).

- **Out-of-order resilience**: Skipped message keys can be cached up to a bounded window so delayed or reordered packets still decrypt without stalling the session.
- **Group scaling bottleneck**: Extending pairwise Double Ratchet to a group of N devices requires O(N) encryptions per message or per Sender-Key rotation on member removal, which becomes costly for large collaborative workspaces.

### 2.2 RFC 9420 MLS and TreeKEM (E29)

Messaging Layer Security (RFC 9420) standardizes asynchronous Continuous Group Key Agreement (CGKA) over a left-balanced binary ratchet tree (TreeKEM) (see [RFC 9420: MLS Protocol](https://datatracker.ietf.org/doc/html/rfc9420) and [MLS Overview](https://messaginglayersecurity.rocks/)).

- **Logarithmic member updates**: Adding or removing a member updates only the O(log N) nodes along the direct path from the committer's leaf to the root, broadcasting a single Commit message that advances every remaining member to a fresh epoch secret.
- **Delivery Service ordering**: MLS separates Authentication Service (identity verification) from Delivery Service (total ordering of Commits per epoch); every Commit carries a transcript hash preventing silent fork or rollback of group membership.

### 2.3 OpenMLS and Epoch Exporters (E30)

OpenMLS provides a pure-Rust implementation of RFC 9420 suitable for embedding inside ID's Rust workspace (see [OpenMLS Book](https://book.openmls.tech/) and [openmls/openmls Repository](https://github.com/openmls/openmls)).

- **Application key export**: Beyond encrypting individual MLS application messages, `export_secret(label, context, key_length)` derives deterministic symmetric keys bound to the current group epoch, allowing ID to encrypt bulk CRDT snapshots, blob chunks, or sub-channels with standard AEAD while delegating membership and key rotation to MLS.

## 3. Comparative Summary

| Protocol               | Group Cost (Remove/Rotate)  | Post-Compromise Healing | Ordering Requirement     | Best Fit in ID                                 |
| ---------------------- | --------------------------- | ----------------------- | ------------------------ | ---------------------------------------------- |
| Signal Double Ratchet  | O(N) pairwise or Sender Key | Yes (per DH round trip) | None (tolerates reorder) | 1-to-1 peer sessions, DMs                      |
| RFC 9420 MLS (TreeKEM) | O(log N) Commit             | Yes (per leaf update)   | Total order on Commits   | Shared multi-device spaces (3 to 50k+ members) |
| MLS Epoch Exporter     | O(1) AEAD per blob          | Inherited per MLS epoch | Epoch ID tagged on blobs | Encrypted CRDT journals and media blobs        |

## 4. Design Takeaways for ID

1. **Use MLS epoch exporters to decouple group membership from storage encryption**: Let OpenMLS manage device add/remove/rotate epochs, and tag journal chunks or blobs with `(group_id, epoch)` so offline peers can decrypt historical epochs cleanly.
2. **Enforce strict Commit ordering at the space relay**: Because MLS requires a linear sequence of Commits per epoch, design space relays to serialize Commit proposals while still allowing arbitrary concurrent application data deltas within an epoch.
3. **Retain old epoch decryption keys only under explicit history-visibility policy**: Evicted members must not receive future epoch keys, while newly added members only see prior history if explicitly granted a wrapped history-key capability.

## 5. References

1. [Signal Double Ratchet Specification](https://signal.org/docs/specifications/doubleratchet/)
2. [RFC 9420: Messaging Layer Security (MLS)](https://datatracker.ietf.org/doc/html/rfc9420)
3. [Messaging Layer Security Overview](https://messaginglayersecurity.rocks/)
4. [OpenMLS Book](https://book.openmls.tech/)
5. [openmls/openmls Repository](https://github.com/openmls/openmls)
   | Protocol | Group Cost (Remove/Rotate) | Post-Compromise Healing | Ordering Requirement | Best Fit in ID |
   | --- | --- | --- | --- | --- |
   | Signal Double Ratchet | O(N) pairwise or Sender Key | Yes (per DH round trip) | None (tolerates reorder) | 1-to-1 peer sessions, DMs |
   | RFC 9420 MLS (TreeKEM) | O(log N) Commit | Yes (per leaf update) | Total order on Commits | Shared multi-device spaces (3 to 50k+ members) |
   | MLS Epoch Exporter | O(1) AEAD per blob | Inherited per MLS epoch | Epoch ID tagged on blobs | Encrypted CRDT journals and media blobs |
