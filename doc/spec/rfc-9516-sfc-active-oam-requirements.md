# RFC 9516: Active Operations, Administration, and Maintenance (OAM) for Service Function Chaining (SFC)

- **RFC**: [RFC 9516](https://www.rfc-editor.org/info/rfc9516/)
- **Title**: Active Operations, Administration, and Maintenance (OAM) for Service Function Chaining (SFC)
- **Published**: November 2023
- **Status**: Proposed Standard
- **Stream / Working Group**: IETF / Service Function Chaining (SFC) Working Group (Routing Area)
- **Authors**: G. Mirsky, W. Meng, T. Ao, B. Khasnabish, K. Leung, G. Mishra
- **DOI**: `10.17487/RFC9516`

## 1. Scope and Requirements (REQ1-REQ8)

RFC 9516 defines Fault Management (FM) active OAM requirements, an NSH Active OAM Header, and the **SFC Echo Request/Reply** and **SFP Consistency Verification (CVReq/CVRep)** mechanisms for Service Function Chaining (RFC 7665) using Network Service Header (NSH, RFC 8300) encapsulation within a single administrative domain. Performance Monitoring OAM (RFC 8924) and non-NSH encapsulations (e.g., MPLS, RFC 8595) are out of scope.

| Req    | Requirement Summary                                           | RFC 9516 Mechanism                                             |
| ------ | ------------------------------------------------------------- | -------------------------------------------------------------- |
| `REQ1` | Fate sharing with monitored SFC data in the forward direction | SFC Echo Request/Reply over NSH (Section 6)                    |
| `REQ2` | Continuity monitoring of an SFP between any of its elements   | SFP tracing / Echo Request/Reply (Section 6.5.4)               |
| `REQ3` | Remote Defect Indication (RDI) from egress to ingress         | SFC Echo Request/Reply (Section 6)                             |
| `REQ4` | Connectivity verification of the SFP                          | SFP tracing (Section 6.5.4)                                    |
| `REQ5` | Fault localization of loss of continuity within an SFP        | SFP consistency verification (Section 6.6)                     |
| `REQ6` | SFP tracing to discover the Rendered Service Path (RSP)       | Traceroute mode (Section 6.5.4) and CVReq/CVRep (Section 6.6)  |
| `REQ7` | Discover and exercise all available RSPs across SF instances  | Traceroute with ECMP/LAG flow elements (Section 6.5.4)         |
| `REQ8` | Remotely triggered on-demand FM with responses to initiator   | Extensible via Echo Request proxy (out of scope; cf. RFC 7555) |

## 2. NSH Identification and SFC Active OAM Header

- **NSH Identification**: `Next Protocol` MUST be set to `0x07` (`SFC Active OAM`), and the NSH `O` bit MUST be set (RFC 9451). If `O = 0` with `Next Protocol = 0x07`, an implementation MUST report the error (rate-limited) and SHOULD drop the packet.
- **SFC Active OAM Header** (4 octets immediately following the NSH):

```text
 0                   1                   2                   3
 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|   V   |  Msg Type |  Reserved |            Length             |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
~                 SFC Active OAM Control Packet                 ~
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
```

- `V` (4 bits): Version, currently `0`.
- `Msg Type` (6 bits): `1` = `SFC Echo Request/Reply` (`0` and `63` reserved).
- `Reserved` (6 bits): MUST be zeroed on transmission, ignored on receipt.
- `Length` (16 bits): Control packet length in octets (`16` octets when no TLVs are present).

## 3. SFC Echo Request/Reply Control Packet

```text
 0                   1                   2                   3
 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|       Echo Request Flags      |           Reserved            |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|   Echo Type   |  Reply Mode   |  Return Code  |Return Subcode |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|                        Sender's Handle                        |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|                        Sequence Number                        |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
~                             TLVs                              ~
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
```

- **Echo Request Flags** (16 bits) & **Reserved** (16 bits): Zeroed on transmission, ignored on receipt (flags 0-15 unassigned, Standards Action).
- **Sender's Handle** (32 bits) & **Sequence Number** (32 bits): Pseudorandomly initialized (RFC 4086; Sequence Number monotonically increments per session) and echoed unchanged in replies for correlation and off-path spoofing defense.
- **Return Subcode** (8 bits): MUST be `0` for all Return Codes defined in RFC 9516.

### 3.1 Echo Types, Reply Modes, Return Codes, and TLVs

| Registry                   | Assigned Values                                                                                                                                                                                                                                                                                                                    |
| -------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `SFC Echo Types`           | `1` Echo Request, `2` Echo Reply, `3` SFP Consistency Verification Request (`CVReq`), `4` SFP Consistency Verification Reply (`CVRep`)                                                                                                                                                                                             |
| `SFC Echo Reply Modes`     | `1` Do Not Reply, `2` Reply via IPv4/IPv6 UDP Packet, `4` Reply via Specified Path, `5` Reply via IPv4/IPv6 UDP with integrity protection (RFC 9145), `7` Reply via Specified Path with integrity protection                                                                                                                       |
| `SFC Echo Return Codes`    | `0` No Error, `1` Malformed Echo Request, `2` Ununderstood TLV(s), `3` Authentication failed, `4` SFC TTL Exceeded, `5` End of the SFP, `6` Reply SFP TLV missing, `7` Reply SFP not found, `8` Unverifiable Reply SFP                                                                                                             |
| `SFC Active OAM TLV Types` | `1` Source ID TLV (`Length` 8 for IPv4 or 20 for IPv6: UDP Port + IP), `2` Errored TLVs, `3` Reply Service Function Path (`Length = 4`: 3-byte Reply SPI + 1-byte SI), `4` SFF Information Record (SPI + SF Info Sub-TLVs), `5` SF Information Sub-TLV (`SI`, 2-byte `SF Type` per RFC 9015, 1-byte `SF ID Type`, `SF Identifier`) |
| `SF Identifier Types`      | `1` IPv4, `2` IPv6, `3` MAC                                                                                                                                                                                                                                                                                                        |

## 4. Operational Procedures

1. **Punting Triggers**: SFFs punt an SFC Echo Request to the control plane upon NSH TTL expiration, NSH Service Index expiration, or reaching the terminal SFF of an SFP.
2. **Validation Order**: Verify RFC 9145 MAC Context Header integrity first (Return Code `3` on failure), validate `Source ID TLV` (drop and rate-limit log if malformed), verify packet/TLV structure (Return Codes `1` or `2` with optional `Errored TLVs TLV`), then emit Return Code `5` (End of SFP), `4` (transit SFF with `TTL = 1`), or `0` (No Error).
3. **SFP Traceroute**: Transmit Echo Requests starting at NSH `TTL = 1`, incrementing by `1` per hop until Return Code `5` ("End of the SFP") is received. Preserve ECMP/LAG hash fields (e.g., IPv6 Flow Label RFC 6437 or Flow ID RFC 9263) for fate sharing.
4. **SFP Consistency Verification (`CVReq` / `CVRep`)**: Every SFF receiving `CVReq` (`Echo Type = 3`) sends a single `CVRep` (`Echo Type = 4`) containing an `SFF Information Record TLV` (`Type = 4`) with `SF Information Sub-TLV` entries (`Type = 5`) -- separate sub-TLVs for multiple sequential SF hops, or sequential `SF Identifier` entries within one sub-TLV for load-balanced SFs sharing the same `SF Type`, `Service Index`, and `SF ID Type` -- and forwards `CVReq` downstream.

## 5. Security and Operational Considerations

- **Integrity and Confidentiality**: RECOMMENDED to use RFC 9145 Context Headers (`MAC#1` avoids per-hop recomputation as NSH TTL decrements; `MAC#2` detects `O`-bit tampering) or underlay IPsec AH/ESP (RFC 4302, RFC 4303).
- **DoS and Information Disclosure**: Implementations MUST throttle control-plane OAM punting, verify that Echo Request sources belong to the SFP, and validate `CVReq` `Source ID TLV` addresses against an access list before disclosing SFF/SF topology.

## 6. References

- [RFC 9516](https://www.rfc-editor.org/info/rfc9516/): Active OAM for Service Function Chaining (SFC)
- RFC 7665: Service Function Chaining (SFC) Architecture
- RFC 8300: Network Service Header (NSH)
- RFC 8924: SFC OAM Framework
- RFC 9015: BGP Control Plane for NSH in SFC
- RFC 9145: Integrity Protection for NSH and Encryption of Sensitive Context Headers
- RFC 9451: OAM Packet and Behavior in the NSH
