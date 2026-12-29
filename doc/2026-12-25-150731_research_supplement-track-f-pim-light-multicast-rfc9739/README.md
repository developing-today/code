# Research Supplement: Track F (F904-F906) -- RFC 9739 Protocol Independent Multicast Light (PIM Light)

- **Batch**: `21513-b684` (`offset-producer-seat`)
- **Workstream**: Continuation target `developing-today/code #21513` (Refs #21513, #18437, #20785)
- **Primary Source**: [RFC 9739: Protocol Independent Multicast Light (PIM Light)](https://www.rfc-editor.org/info/rfc9739/) (Proposed Standard, March 2025; H. Bidgoli, Ed., S. Venaas, M. Mishra, Z. Zhang, M. McBride; PIM WG)
- **Related Standards**: RFC 7761 (PIM-SM), RFC 8279 (BIER), RFC 6559 (PIM Over Reliable Transport / PORT), RFC 5796 (PIM IPsec), RFC 4607 (SSM)

## 1. Executive Summary

RFC 9739 defines Protocol Independent Multicast Light (PIM Light) and the PIM Light Interface (PLI), enabling routers to signal PIM Sparse Mode (PIM-SM) and Source-Specific Multicast (PIM-SSM) Join/Prune state across networks that cannot or should not maintain full PIM Hello neighbor adjacencies -- most notably Bit Index Explicit Replication (BIER, RFC 8279) cores interconnecting multiple PIM domains. By stripping away PIM Hello discovery, Designated Router (DR) election, and PIM Assert on PLIs while enforcing explicit interface opt-in and external failure detection, PIM Light minimizes control-plane state without introducing forwarding loops.

## 2. Normative PLI Rules & Message Filtering (F904)

### 2.1 Supported Message Types (Section 3.1)

A PLI accepts only a strict allowlist of PIM message types and MUST NOT process any others:

- Type 1 (`Register`), Type 2 (`Register Stop`), Type 3 (`Join/Prune`), Type 8 (`Candidate RP Advertisement`), Type 13.0 (`PIM Packed Null-Register`), Type 13.1 (`PIM Packed Register-Stop`), and future unicast-addressed PIM message types.
- PIM Dense Mode (RFC 3973) and BIDIR-PIM (RFC 5015) are explicitly unsupported (Section 3.6).

### 2.2 Operational Consequences of Omitting Hello Messages (Sections 3.2-3.5)

- **Explicit PLI Opt-In (Section 3.3)**: Join/Prune messages from non-neighbors MUST be dropped unless PLI is explicitly enabled (or auto-instantiated on a logical BIER interface).
- **Join Attributes (Section 3.2.1)**: Because neighbor capability negotiation via Hello is absent, a PLI SHOULD NOT send Join Attributes (RFC 5384) unless explicitly configured or mandated by a companion RFC.
- **No DR Election or PIM Assert (Sections 3.2.2-3.2.3)**: Redundant edge routers MUST run full PIM adjacency and DR election inside their adjacent PIM domains, or use deterministic single-upstream selection (e.g., SPF + lowest/highest IP tie-break across BIER border routers) so downstream receivers never get duplicate multicast streams.
- **Liveness & Pruning (Section 3.4)**: Without Hello timeouts, dead PLI peers leave stale outgoing interfaces (OIFs) transmitting until expiry unless paired with an external liveness protocol such as BFD or BIER edge reachability tracking to prune `(S,G)` state immediately.
- **Reliable Transport (PORT, Section 3.5)**: When running PIM over TCP/SCTP port 8471 (RFC 6559), the PLI must be statically configured with the Connection ID, and TCP endpoints must explicitly configure active vs. passive open roles to avoid call collision (SCTP handles call collision natively).

## 3. Security Controls (F905)

Section 5 establishes defense-in-depth for neighborless Join/Prune acceptance:

1. Strict interface gating: discard neighborless Join/Prune packets on all non-PLI interfaces.
2. Route policy filtering: accept only authorized `(S,G)` pairs and drop all others.
3. Packet authentication: apply IPsec ESP (or AH) per RFC 5796 to mitigate forged Join/Prune injection, which is the primary remaining vector since Hello and Assert are disabled.

## 4. Relevance to `developing-today/code` (`pkgs/id`) (F906)

1. **Neighborless Fan-Out Signaling**: In `pkgs/id` pub/sub and sync overlays spanning relays where full peer-to-peer Hello meshes are too chatty, RFC 9739's PLI model shows how to accept subscription updates without neighbor state while relying on explicit interface opt-in and `(S,G)` allowlists.
2. **Deterministic Tie-Breaking to Prevent Duplicates**: Replacing dynamic Assert/DR protocols with deterministic edge selection (such as lowest/highest peer ID) simplifies relay fan-out deduplication.
3. **Decoupled Liveness Pruning**: Pairing stateless subscription edges with out-of-band liveness probes (BFD-style keepalives) prevents zombie fan-out streams after peer crashes.

## 5. Verification Notes

This research supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm that the primary RFC URL resolves, all supported PIM message types and PORT port `8471` match RFC 9739 Sections 3-5, and the file introduces no broken links or non-ASCII characters.
