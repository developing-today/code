# RFC 9933: Carrying SR-Algorithm in Path Computation Element Communication Protocol (PCEP)

- **RFC:** 9933
- **Title:** Carrying SR-Algorithm in Path Computation Element Communication Protocol (PCEP)
- **Status:** Proposed Standard (IETF Standards Track; PCE WG, Routing Area)
- **Published:** July 2026
- **Authors:** S. Sidor, Z. Rose (Cisco), S. Peng (ZTE), S. Peng (Huawei), A. Stone (Nokia)
- **Updates:** RFC 8664, RFC 9603
- **DOI:** `10.17487/RFC9933`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9933/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Scope & Purpose

RFC 9933 extends the Path Computation Element Communication Protocol (PCEP) for both **SR-MPLS** (Path Setup Type `PST=1`, updating RFC 8664) and **SRv6** (`PST=3`, updating RFC 9603) to:

1. Carry per-SID **SR-Algorithm** values in SR-ERO/SR-RRO and SRv6-ERO/SRv6-RRO subobjects.
2. Signal path-level **SR-Algorithm constraints** (including IGP Flexible Algorithm) via a new TLV in the LSPA object.
3. Extend the PCEP **METRIC** object with Flexible Algorithm metric types (Path Min Delay, Path Bandwidth, and User-Defined Metrics).

## 2. Capability Negotiation in OPEN (Sections 4.1, 9.1-9.2)

Both PCEP peers MUST advertise the `S` (SR-Algorithm Capability) flag set to `1` for the LSP's Path Setup Type before exchanging SR-Algorithm subobject fields or TLVs:

| Capability TLV        | Path Setup Type | `S` Flag Bit Position |
| --------------------- | --------------- | --------------------- |
| `SR-PCE-CAPABILITY`   | PST=1 (SR-MPLS) | Bit 5                 |
| `SRv6-PCE-CAPABILITY` | PST=3 (SRv6)    | Bit 13                |

- **Unauthorized Use Error:** If a peer sends SR-Algorithm encodings without both peers having advertised `S=1` for that PST, the receiver MUST respond with `PCErr`:
  - `Error-Type = 19` (Invalid Operation)
  - `Error-value = 33` (Attempted use of SR-Algorithm without advertised capability)

## 3. Subobject Extensions (Sections 4.2-4.3, 5.1, 9.3-9.4)

### 3.1 SR-ERO and SR-RRO Subobjects (Updates RFC 8664)

- Defines the **`A` (SR-Algorithm Flag)** at **bit 7** in the flags byte (`|Flags|A|F|S|C|M|`).
- When `A=1`, appends a variable-length **Subobject Extension Block (SEB)**:
  - Minimum length: 4 bytes; total SEB length MUST be a multiple of 4 bytes.
  - First 4 bytes: 24-bit Unassigned field (MUST be zero on send, ignored on receipt) followed by 8-bit `Algorithm` (from the IANA IGP Algorithm Types registry).
- Length validation for NAI Types `NT=0..6` is updated to `base_len + size(SEB)`.
- **Error Handling:**
  - Length vs. `A`-flag mismatch: `PCErr Error-Type=10, Error-value=11` (Malformed object).
  - Missing SID index in the SR-DB for the specified algorithm: `PCErr Error-Type=10, Error-value=14` (Unknown SID).

### 3.2 SRv6-ERO and SRv6-RRO Subobjects (Updates RFC 9603)

- Defines the **`A` (SR-Algorithm Flag)** at **bit 7** in the flags byte (`|Flags|A|V|T|F|S|`).
- Carves an 8-bit `Algorithm` field out of the existing 16-bit Reserved field (yielding 8-bit Reserved + 8-bit `Algorithm`).
- The overall SRv6-ERO/SRv6-RRO subobject length is **unchanged**.

## 4. SR-Algorithm TLV in LSPA (Sections 4.4, 5.2, 9.5)

- **TLV Type:** `66` (`SR-ALGORITHM`), **Length:** `4` bytes.
- **Value Layout:** 16-bit Reserved (zero) + 8-bit Flags + 8-bit `Algorithm`.
- **Flags:** `S` (Strict bit). If `S=1`, path computation MUST fail if the constraint cannot be satisfied; if `S=0`, the PCE falls back to unconstrained computation.
- **Validity:** Valid only for `PST=1` or `PST=3`. If multiple instances appear in LSPA, only the first instance is processed.
- **Algorithm Range `0..127` (Section 5.2.1):** Applies SID filtering (e.g., `0` = SPF, `1` = Strict-SPF). An unsupported algorithm combination triggers `PCErr Error-Type=19, Error-value=34` (Unsupported combination of constraints).
- **Algorithm Range `128..255` (Section 5.2.2, Flex-Algo):**
  - The PCE enforces Flexible Algorithm Definition (FAD) topology pruning rules per RFC 9350, RFC 9843, and RFC 9917.
  - The PCE MUST optimize on the winning FAD's metric type, overriding any PCC-supplied optimization metric type.
  - Unsatisfiable or unsupported constraints yield an empty ERO (for `PCInitiate`/`PCUpd`) or `NO-PATH` (for `PCRep`).

## 5. METRIC Object Extensions (Sections 4.5, 9.6)

Metric values are encoded as IEEE 754 32-bit floating-point numbers (24-bit unsigned integer metrics converted per IEEE 754-2019):

| Metric Type (`T`) | Name                | Semantics                                                  |
| ----------------- | ------------------- | ---------------------------------------------------------- |
| `22`              | Path Min Delay      | P2P sum of link minimum delays in microseconds             |
| `23`              | P2MP Path Min Delay | Maximum end-to-end Path Min Delay across P2MP destinations |
| `24`              | Path Bandwidth      | P2P sum per RFC 9843                                       |
| `25`              | P2MP Path Bandwidth | Maximum across P2MP destinations                           |
| `128..255`        | User-defined metric | Direct mapping to IGP Metric-Type `128..255`               |

## 6. Security Considerations (Section 8)

Securing PCEP sessions with TLS (RFC 8253, RFC 9916, and RFC 9325) is RECOMMENDED to protect SR-Algorithm constraints, ERO/RRO state, and topology-derived metric disclosures from tampering or eavesdropping.

## 7. Conformance Checklist

- [ ] Gate all SR-Algorithm subobject flags and LSPA TLVs on bilateral `S=1` capability negotiation (`Error-Type=19, Error-value=33` on violation).
- [ ] Validate SR-ERO/SR-RRO SEB 4-byte alignment and length against `A` flag (`Error-Type=10, Error-value=11`).
- [ ] Preserve SRv6-ERO/SRv6-RRO total length by placing `Algorithm` in the lower 8 bits of the former 16-bit Reserved field.
- [ ] Process only the first `SR-ALGORITHM` TLV (`Type=66`) in LSPA and enforce `S` (Strict) fallback semantics.
- [ ] For Flex-Algo (`128..255`), optimize strictly on the winning FAD metric type and support METRIC types `22..25` and `128..255`.
