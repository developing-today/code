# RFC 10014: Guidelines for Characterizing the Term "OAM" (BCP 161)

- **Canonical Source**: https://www.rfc-editor.org/info/rfc10014/
- **RFC Number**: 10014 (BCP 161)
- **Category**: Best Current Practice (IETF Stream)
- **Updates**: RFC 6291 (extends RFC 6291 without modifying its existing text)
- **Working Group / Area**: OPSAWG / OPS (Operations and Management)
- **Publication Date**: June 2026
- **DOI**: 10.17487/RFC10014
- **Authors**: C. Pignataro (Blue Fern Consulting), A. Farrel (Old Dog Consulting), T. Mizrahi (Huawei)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Core Recommendation

RFC 10014 (part of BCP 161, updating RFC 6291) establishes precise terminology
for Operations, Administration, and Maintenance (OAM) in packet networks.

Historically, the terms **"in-band"** and **"out-of-band"** have been
overloaded with incompatible meanings across IETF specifications (for example,
RFC 5085 VCCV, RFC 9197 IOAM, and RFC 9551 DetNet). RFC 10014 recommends
**avoiding "in-band" and "out-of-band"** when specifying OAM mechanisms in new
documents. It does not retroactively alter terminology in existing RFCs.

## 2. Three Orthogonal Classification Criteria (Sections 3.2-3.4)

Instead of "in-band" / "out-of-band", specifications SHOULD characterize OAM
mechanisms along three explicit axes:

### 2.1 Mode (Section 3.2, aligned with RFC 7799)

| Term                 | Definition                                                                                                       | Examples                                           |
| -------------------- | ---------------------------------------------------------------------------------------------------------------- | -------------------------------------------------- |
| `Active OAM`         | Generates dedicated OAM packets injected into the network.                                                       | MPLS LSP Ping / echo (RFC 8029), IP Ping.          |
| `Passive OAM`        | Observes existing user data streams without generating dedicated OAM packets or modifying data packets.          | Flow observation / telemetry taps.                 |
| `Hybrid OAM`         | Combines active and passive elements: Type I (single data stream) or Type II (multiple streams).                 | Direct Loss Measurement (RFC 6374, Hybrid Type I). |
| `In-Data-Packet OAM` | Newly defined specific case of Hybrid Type I OAM that carries OAM information directly inside user data packets. | IOAM (RFC 9197), Alternate Marking (RFC 9341).     |

Note: Not all Hybrid Type I mechanisms are `In-Data-Packet OAM`. For example,
Direct Loss Measurement (RFC 6374) is Hybrid Type I because it correlates
packet counters with a single data stream, but it does not embed OAM fields
inside the data packets themselves.

### 2.2 Path Congruence (Section 3.3)

- `Path-Congruent OAM`: OAM packets traverse the exact same sequence of nodes
  and links as the monitored data traffic (for example, VCCV Type 1 in RFC
  5085).
- `Non-Path-Congruent OAM`: OAM packets do not necessarily traverse the exact
  same nodes and links as the monitored data traffic.

### 2.3 Forwarding Treatment (Section 3.4)

- `Equal-Forwarding-Treatment OAM`: OAM packets receive the same forwarding,
  QoS, queuing, and Packet Replication, Elimination, and Ordering Functions
  (PREOF) treatment as the monitored data traffic. Combining
  `Path-Congruent OAM` with `Equal-Forwarding-Treatment OAM` yields
  fate-sharing as described in RFC 7276.
- `Different-Forwarding-Treatment OAM`: OAM packets receive different
  forwarding or QoS treatment than the monitored data traffic (for example,
  high-priority BFD control packets per RFC 5880).

## 3. Valid Combinations and Constraints (Section 3.5)

Two structural invariants constrain the three axes:

1. **Passive OAM**: Because `Passive OAM` generates no dedicated OAM packets,
   the Path Congruence and Forwarding Treatment criteria do NOT apply.
2. **Path vs. Treatment Dependency**: `Non-Path-Congruent OAM` CANNOT be
   `Equal-Forwarding-Treatment OAM` (packets traversing different nodes or
   links cannot share identical forwarding treatment).

## 4. Specification Conformance Template (Section 3.7)

Documents adopting RFC 10014 terminology SHOULD include the following
conformance statement:

```text
OAM terms [INSERT TERMS] are to be interpreted as described in [RFC10014].
```

## 5. IANA Considerations

RFC 10014 has **no IANA actions**.

## 6. Implementation and Documentation Checklist for `developing-today/code`

1. Replace ambiguous "in-band" / "out-of-band" labels in new OAM design docs,
   telemetry schemas, and probe metadata with the three RFC 10014 axes.
2. Enforce the Section 3.5 validation constraints in OAM capability models:
   - Disallow path/treatment attributes on `Passive OAM`.
   - Reject (`Non-Path-Congruent OAM`, `Equal-Forwarding-Treatment OAM`).
3. Include the Section 3.7 conformance boilerplate when authoring protocol
   or observability specs that reference these terms.
