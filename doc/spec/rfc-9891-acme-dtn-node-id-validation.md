# RFC 9891: ACME Delay-Tolerant Networking (DTN) Node ID Validation Extension

- **Status:** Experimental (November 2025)
- **IETF Stream / WG / Area:** IETF / ACME Working Group / SEC Area
- **Author:** B. Sipos
- **DOI:** `10.17487/RFC9891`
- **Canonical Reference:** <https://www.rfc-editor.org/info/rfc9891/>
- **Related Standards:** RFC 8555 (ACME), RFC 9171 (Bundle Protocol Version 7 / BPv7), RFC 9172 (BPSec), RFC 9174 (TCPCLv4 / Bundle Security Certificates), RFC 9052 / RFC 9053 (COSE)

## 1. Purpose and Scope

RFC 9891 extends the Automated Certificate Management Environment (ACME, RFC 8555) so an ACME server can automatically validate control over a Delay-Tolerant Networking (DTN) Node ID -- a singleton Bundle Protocol Version 7 (BPv7, RFC 9171) Endpoint ID (such as a `dtn:` or `ipn:` URI) -- before issuing Bundle Security X.509 certificates (RFC 9174 Section 4.4).

Issued certificates carry the validated Node ID as a percent-encoded `IA5String` in the `id-on-bundleEID` Subject Alternative Name (SAN) `otherName` extension, paired with the `id-kp-bundleSecurity` Extended Key Usage (EKU). Supported Certificate Signing Request (CSR) key usages include signing-only (`digitalSignature` / `nonRepudiation`), encryption-only (`keyEncipherment` / `keyAgreement`), and dual-use certificates.

## 2. ACME Identifier and Validation Method

- **ACME Identifier Type:** `"bundleEID"`
  - Value MUST be a valid singleton BPv7 Endpoint ID URI.
  - Servers MUST reject malformed syntax or invalid percent-decoding with ACME error `"malformed"`.
  - Servers MUST reject unsupported URI schemes with ACME error `"rejectedIdentifier"`.
- **ACME Validation Method:** `"bp-nodeid-00"` (applicable to `"bundleEID"` identifiers; ACME Validation Methods `ACME` column: `Y`).

## 3. Split-Token Challenge Protocol

To bind the HTTPS ACME control session to the BPv7 data-plane Node ID without exposing the full key authorization over the BP network, RFC 9891 uses a **split-token** design:

1. **ACME Challenge Object (ACME Server -> Client over HTTPS):**
   - `id-chal`: Challenge identifier with at least 128 bits of entropy, encoded as unpadded base64url.
   - `token-chal`: Challenge token with at least 128 bits of entropy, encoded as unpadded base64url. **`token-chal` MUST NOT be transmitted over the BP channel.**
2. **ACME Challenge Response Object (Client -> ACME Server over HTTPS):**
   - Optional `rtt` field (number in seconds, minimum `0`) advising the expected BP round-trip time.
   - The server's response-wait interval SHOULD be set to `2 * rtt`, clamped to at least `1` second and at most `60` seconds for terrestrial DTN deployments.

## 4. BPv7 Challenge and Response Bundles (Sections 3.3-3.4, Appendix A)

Validation exchanges use BPv7 Administrative Record Type Code **`255`** (`0xFF`, `ACME Node ID Validation`).

### 4.1 Wire Format (CBOR Map)

```cddl
acme-nodeid-record = {
  1 => bstr,              ; id-chal (decoded raw bytes)
  2 => bstr,              ; token-bundle (>= 128 bits entropy)
  ? 3 => [int, bstr],     ; [cose-hash-alg, digest] (Response Bundle)
  ? 4 => [+ int],         ; supported COSE hash algorithm IDs (Challenge Bundle)
}
```

### 4.2 Challenge Bundle (Validator -> Target Node ID)

- **Bundle Processing Control Flags:** Sets `user-app-ack` (`0x22` including administrative record flag `0x02`).
- **Payload Fields:** Key `1` (`id-chal`), Key `2` (`token-bundle`, at least 128 bits of fresh entropy), and Key `4` (non-empty array of supported COSE hash algorithm IDs; **SHA-256, COSE algorithm `-16`, MUST be supported**).
- **BPSec Protection:** MUST carry a BPSec Block Integrity Block (BIB) covering both the primary block and the payload block, and MUST NOT be encrypted with a Block Confidentiality Block (BCB).

### 4.3 Response Bundle (Target Node ID -> Validator)

- **Bundle Processing Control Flags:** Clears `user-app-ack` (administrative record flag `0x02` only).
- **Payload Fields:** Echoes Key `1` (`id-chal`) and Key `2` (`token-bundle`), and includes Key `3` as `[alg, digest]`.
- **Key Authorization Digest:** Computed with the selected COSE hash algorithm `alg` over the concatenation:
  `token-bundle || token-chal || "." || thumbprint`
  where `thumbprint` is the ACME account JWK thumbprint per RFC 8555 Section 8.1.
- **BPSec Protection:** MUST carry a BPSec BIB covering both the primary block and the payload block, and MUST NOT be BCB-encrypted.

## 5. Multi-Perspective Validation and Integrity Gateways (Sections 3.5, 4)

- **Multi-Perspective Validation (Section 3.5):** A CA may dispatch independent Challenge Bundles from a primary validator and multiple secondary vantage points. The recommended quorum policy requires the primary perspective to succeed with at most 1 secondary failure; validation failure returns ACME error `"incorrectResponse"` with per-perspective `subproblems`.
- **Bundle Integrity Gateways (Section 4):** Similar to DKIM for email, a domain-edge Bundle Integrity Gateway can attest the originating Node ID by attaching a verifiable BPSec BIB to outbound Response Bundles on behalf of constrained DTN endpoints.

## 6. IANA Registrations

| Registry                                  | Registered Entry | Details                                 |
| :---------------------------------------- | :--------------- | :-------------------------------------- |
| ACME Identifier Types                     | `bundleEID`      | Singleton BPv7 Endpoint ID              |
| ACME Validation Methods                   | `bp-nodeid-00`   | Identifier Type: `bundleEID`, ACME: `Y` |
| Bundle Administrative Record Types (BPv7) | `255` (`0xFF`)   | `ACME Node ID Validation`               |

## 7. Conformance Checklist

- [ ] Validate `"bundleEID"` identifiers, returning `"malformed"` on bad syntax/percent-encoding and `"rejectedIdentifier"` on unsupported schemes.
- [ ] Generate >=128-bit unpadded base64url `id-chal` and `token-chal`, keeping `token-chal` strictly off the BP channel.
- [ ] Clamp `2 * rtt` wait intervals (`[1s, 60s]` for terrestrial DTN) and support COSE SHA-256 (`-16`).
- [ ] Encode/decode BPv7 Admin Record Type `255` CBOR maps with `0x22` (challenge) / `0x02` (response) flags and mandatory BPSec BIB (no BCB).
- [ ] Compute Response digest over `token-bundle || token-chal || "." || thumbprint` and support multi-perspective `"incorrectResponse"` subproblems.
