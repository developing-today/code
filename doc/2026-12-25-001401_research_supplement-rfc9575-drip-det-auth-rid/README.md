# Research Supplement: IETF RFC 9575 - DRIP Entity Tag (DET) Authentication Formats and Protocols for Broadcast Remote Identification (RID)

- **Batch / Track**: `21513-b654` / Track B (`B865-B867`)
- **Primary Source**: IETF RFC 9575, *DRIP Entity Tag (DET) Authentication Formats and Protocols for Broadcast Remote Identification (RID)* (Proposed Standard, Internet Area, A. Wiethuechter, S. Card, R. Moskowitz, June 2024)
- **Canonical Reference**: `https://www.rfc-editor.org/info/rfc9575/`
- **Programme References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Problem Statement

ASTM F3411 defines Broadcast Remote Identification (RID) Authentication Message framing for Unmanned Aircraft (UA), but intentionally leaves specific cryptographic authentication formats and verification protocols unspecified. RFC 9575 defines Drone Remote Identification Protocol (DRIP) message types and authentication formats carried inside Broadcast RID Authentication Messages so observers can cryptographically verify that attached and recently detached RID messages were signed by the registered owner of the claimed **DRIP Entity Tag (DET)**.

## 2. Normative Specification Summary

### 2.1 Framing, Signatures, and Additional Data

- Over legacy transports, Broadcast RID Authentication Messages are fragmented into pages, with each page sent in a separate link-layer frame wrapped by outer ASTM F3411 framing.
- The **Authentication Data / Signature** field carries 0 to 255 octets of opaque authentication data whose length is signaled in the ASTM F3411 Authentication Headers.
- An optional **Additional Data** field (`ADL` octets) follows the Authentication Data / Signature and is **not covered by the signature**. DRIP uses this field to carry **Forward Error Correction (FEC)** parity bytes.
- When FEC is encoded, two rules are REQUIRED:
  1. FEC data MUST start on a new Authentication Page, using null padding before the parity bytes inside Additional Data so `Additional Data Length = padding octets + parity octets`.
  2. The `Last Page Index` field (in Page 0) MUST be incremented by the number of additional pages needed for the Additional Data Length field, null padding, and FEC bytes.

### 2.2 Hierarchical Trust: DRIP Link and Broadcast Endorsements

- A **UA Signature** (64 octets) signs the concatenation of `(VNB, VNA, Evidence, UA DET)` using the UA DET's keypair (with the signature algorithm selected by the DET's Hierarchical Host Identity Tag [HHIT] Suite ID).
- **DRIP Link** Specific Authentication Method (SAM) messages transmit **Broadcast Endorsements** (e.g., `BE: HDA, UA`) establishing trust in the currently broadcast DET/Host Identity (HI) pair.
- A parent entity in the DRIP Identity Management Entity (DIME) hierarchy produces a 64-octet **Signature by Parent** over `(VNB, VNA, DET of Child, HI of Child, DET of Parent)` using the Parent DET's keypair (where the parent of a UA is its HHIT Domain Authority [HDA], and the parent of an HDA is its Registered Assigning Authority [RAA]).

### 2.3 Chained Manifests

- All DRIP Manifests include three special hashes to link broadcast telemetry continuously:
  1. **Previous Manifest Hash**: links back to the immediately preceding Manifest.
  2. **Current Manifest Hash**: hashes the Manifest in which it appears.
  3. **DRIP Link (`BE: HDA, UA`) Hash**: binds the endorsed UA public key directly to the Manifest chain.

## 3. Architectural Relevance to `developing-today/code`

1. **Constrained-Link Cryptographic Chaining**: Combining 64-octet signatures, hash-chained Manifests, and unauthenticated post-signature FEC parity pages provides a concrete pattern for verifiable broadcast telemetry over lossy, small-MTU links.
2. **Offline Hierarchical Endorsements**: Embedding `BE: HDA, UA` Broadcast Endorsements inline lets disconnected receivers verify device identity chains without real-time registry round-trips.
3. **Strict Boundary Between Signed Payload and Transport Redundancy**: Keeping FEC parity inside unsigned Additional Data aligned to page boundaries avoids invalidating signatures during packet recovery.

## 4. Verification Checklist for Downstream Implementers

- Verify `Additional Data` is excluded from signature verification and that FEC parity starts on a fresh Authentication Page with `Last Page Index` adjusted accordingly.
- Confirm parent endorsements verify over `(VNB, VNA, DET of Child, HI of Child, DET of Parent)` and that `VNB`/`VNA` validity windows are enforced.
- Confirm Manifest chains validate Previous Manifest Hash, Current Manifest Hash, and the DRIP Link (`BE: HDA, UA`) Hash.
