# RFC 9779: Performance Measurement for Segment Routing Networks with the MPLS Data Plane

- Batch: `21513-b692` (Track C: `C916-C918`)
- Issues: `Refs #21513`, `Refs #18437`, `Refs #20785`
- Primary Source: [RFC 9779](https://www.rfc-editor.org/info/rfc9779/) -- _Performance Measurement for Segment Routing Networks with the MPLS Data Plane_ (R. Gandhi, Ed., C. Filsfils, D. Voyer, S. Salsano, M. Chen, IETF MPLS WG, May 2025, Proposed Standard)

## 1. Scope and Architectural Model

RFC 9779 specifies packet loss measurement (LM) and packet delay measurement (DM) procedures for Segment Routing over MPLS (SR-MPLS) links, end-to-end SR-MPLS paths, and SR Policies (RFC 9256). It extends the MPLS Loss and Delay Measurement framework (RFC 6374), UDP Return Object (RFC 7876), and Alternate-Marking Method (RFC 9341), using Path Segment Identifiers (PSIDs, RFC 9545) to isolate per-SR-Policy, per-Candidate-Path, and per-Segment-List counters without per-flow state in the network core.

## 2. Encapsulation, GTSM Security, and ACH Channel Types

- **Data-Path Fate Sharing**: PM Query messages MUST traverse the exact MPLS label stack of the measured link or SR-MPLS path, terminated by the Generic Associated Channel Label (`GAL = 13`, `S = 1`) at the bottom of the label stack.
- **Generalized TTL Security Mechanism (GTSM, RFC 5082)**: Every Label Stack Entry (LSE) in a PM Query message MUST be initialized with `TTL = 255`.
- **ECMP Path Coverage**: Entropy Labels (RFC 6790) are used to steer PM probes across specific ECMP paths without altering the Segment Routing label stack.
- **Destination Validation**: Carrying the Destination Address TLV (Type `129`) enables the responder to verify node identity and return control code `0x1` (Success) or `0x15` (Invalid Destination Node Identifier).

| G-ACh Channel Type | Measurement Function                  |
| ------------------ | ------------------------------------- |
| `0x000A`           | Direct Packet Loss Measurement (LM)   |
| `0x000B`           | Inferred Packet Loss Measurement (LM) |
| `0x000C`           | Packet Delay Measurement (DM)         |
| `0x000D`           | Combined Direct LM + DM               |
| `0x000E`           | Combined Inferred LM + DM             |

## 3. Measurement Modes

1. **One-Way Measurement Mode**: Querier includes the UDP Return Object (URO) TLV (Type `131`, RFC 7876) with the Out-of-band Response Requested control code so the responder returns the PM response over IP/UDP out of band.
2. **Two-Way Measurement Mode**: Responder returns the PM response either in-band on the reverse link or along an explicit reverse SR-MPLS label stack carried in the new Return Path TLV (Type `5`).
3. **Loopback Measurement Mode**: Querier sets the Response flag to `1` and uses Control Code `Loopback Request` (Type `3`), pushing both the forward SR-MPLS label stack and the reverse SR-MPLS label stack onto the probe packet. The responder forwards the probe directly back along the reverse stack in the fast path without punting to the control plane, eliminating responder control-plane jitter and state.

## 4. New Mandatory TLVs and IANA Registries

Per RFC 6374 mandatory TLV rules, a responder receiving an unsupported Mandatory TLV MUST return Control Code `0x17` (Unsupported Mandatory TLV Object).

### 4.1 Return Path TLV (Mandatory Type `5`)

- **Length**: MUST NOT be `0` or `1`.
- **Cardinality & Direction**: At most one Return Path TLV is processed per query; it MUST NOT appear in a PM Response message.
- **Sub-TLV Encapsulation**: Contains a single **Return Path Sub-TLV Type `1` (MPLS Label Stack of the Return Path)** carrying one or more 32-bit MPLS LSEs in network byte order (excluding the GAL/ACH, which the responder prepends/appends as needed).
- **New IANA Registry**: "Return Path Sub-TLV Types" (`0` = Reserved, `1` = MPLS Label Stack of the Return Path, `255` = Reserved).

### 4.2 Block Number TLV (Mandatory Type `6`)

- **Length**: `2` octets (flags + 8-bit Block Number).
- **`R` Flag Semantics**:
  - Clear (`0`) in PM Query messages: identifies the Alternate-Marking block corresponding to Counters 1 and 2 (forward direction).
  - Set (`1`) in PM Response messages: identifies the Alternate-Marking block corresponding to Counters 3 and 4 (reverse direction).
- **Clock Independence**: When combined with PSID-scoped counters and LM query synchronization, the Block Number TLV allows accurate direct loss measurement without requiring tight wall-clock synchronization between ingress and egress nodes.

## 5. Metric Advertisement Integration

Measured delay, packet delay variation (PDV, RFC 5481), and packet loss metrics are advertised into routing and controller protocols via existing TE extensions: OSPF (RFC 7471), IS-IS (RFC 8570), BGP-LS (RFC 8571, RFC 8668), and SR Policy performance extensions (RFC 9356).

## 6. Conformance Checklist and Implementation Invariants

1. Set `TTL = 255` on every MPLS LSE and place `GAL (13, S=1)` at the bottom of the stack on all SR-MPLS PM queries.
2. Validate Mandatory TLV Type `5` (reject length `0` or `1`, process at most one, forbid in responses, validate Sub-TLV Type `1` contains `>= 1` 32-bit LSE).
3. Validate Mandatory TLV Type `6` (length `2`, `R = 0` in queries for Counters 1/2, `R = 1` in responses for Counters 3/4).
4. Return `0x17` for unsupported Mandatory TLVs and `0x15` on Destination Address TLV (Type `129`) mismatch.
5. Support fast-path Loopback mode (`Response = 1`, Control Code `3`) without control-plane punt at the responder.
