# RFC 9789: MPLS Network Actions (MNAs) Framework

- **Batch / Track**: `21513-b695` / Track E (`E919-E921`)
- **Primary Source**: RFC 9789 -- _MPLS Network Actions (MNAs) Framework_ (L. Andersson, S. Bryant, M. Bocci, T. Li; IETF MPLS WG; July 2025; Informational; later updated by RFC 9994)
- **Canonical URL**: https://www.rfc-editor.org/info/rfc9789/
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Architectural Overview and Normative Definitions

RFC 9789 establishes the architectural framework for **MPLS Network Action (MNA)** technologies addressing the requirements in RFC 9613. It generalizes MPLS forwarding actions into arbitrary **network actions** (forwarding, OAM, telemetry, security, slicing) triggered by an MNA packet, which may also mutate router state affecting subsequent packets on the same LSP.

- **Network Action Sub-Stack (NAS)**: A contiguous sequence of Label Stack Entries (LSEs) within the MPLS label stack carrying network action information. Inside a NAS, the Label, Traffic Class (TC), and TTL fields may be redefined by a solution, **while the Bottom-of-Stack (`S`) bit MUST retain its standard meaning**.
- **Network Action Sub-Stack Indicator (NSI)**: The first LSE in a NAS, carrying a special-purpose label (the MNA label) identifying the start of the NAS.
- **Network Action Indicator (NAI)**: Identifies which network action(s) are active on the packet (encoded in-stack or in post-stack data). NAIs are not counted as Ancillary Data.
- **In-Stack Data (ISD)**: Zero or more LSEs inside the NAS carrying ancillary data ordered to match their corresponding NAIs (may be referenced by multiple actions).
- **Post-Stack Data (PSD)**: Ancillary data (and optionally NAIs) carried after the Bottom-of-Stack (`S=1`) LSE, ordered to match their corresponding NASes and NAIs. The MPLS WG assumes at most one ISD encoding solution and at most one PSD encoding solution.

## 2. Scopes, Partial Processing, and Readable Label Depth (RLD)

### 2.1 Action Scopes

1. **Hop by Hop (HbH)**: Processed by every MNA-capable node along the LSP.
2. **Ingress to Egress (I2E)**: Processed only by the egress (final) node on the LSP.
3. **Select**: Processed only by designated nodes along the path (solution must define node-selection semantics).

### 2.2 Partial Processing and Legacy Interaction

- Legacy LSRs that do not recognize the MNA label will discard the packet if the MNA label reaches Top-of-Stack (RFC 3031).
- MNA-capable LSRs encountering an unrecognized active NAI must follow the solution's deterministic policy: (a) halt further NAI processing, (b) drop the packet, (c) execute recognized NAIs while ignoring unrecognized ones, or (d) follow an explicit per-action/in-packet disposition flag.

### 2.3 Readable Label Depth (RLD) and IGP MSD-Type 3

**Readable Label Depth (RLD)** is the number of LSEs from Top-of-Stack that a router can inspect with no performance penalty (generalizing Entropy Readable Label Depth, ERLD, from RFC 8662). Unlike ERLD (which must be advertised as `0` if Entropy Label is unsupported), RLD lets MNA-capable nodes advertise parsing depth independently of EL support.

- **IANA Allocation**: `IGP MSD-Types` registry Value **`3`** = **Readable Label Depth** (Data Plane: `MPLS`, Reference: RFC 9789), advertisable as Node MSD, Link MSD, or both.
- **Mandatory Precedence Rule**: An MNA node **MUST** select the first advertised non-zero value from:
  1. Link RLD
  2. Node RLD
  3. Non-zero Node ERLD
- An ingress node pushing a NAS is responsible for ensuring the entire NAS sits within the RLD of every node expected to process it (using IGP signaling unless out-of-band domain knowledge confirms no RLD constraints).

## 3. Encoding Design Space and Mandatory Action Specification

| Dimension        | Framework Options & Trade-Offs                                                                                                                                                                                                          |
| ---------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| MNA Label (NSI)  | Reuse existing bSPL (must prove backward compatibility or retire per RFC 7274), allocate new bSPL, allocate new eSPL (must justify extra LSE overhead per RFC 9613 Req 9), or operator user-defined label (high coordination overhead). |
| First LSE TC/TTL | Retain standard 3-bit TC + 8-bit TTL (requires extra LSEs for NAIs) vs repurpose those 11 bits for MNA fields.                                                                                                                          |
| NAS Length       | Per-LSE continuation/last bit (1 bit/LSE, arbitrary NAS length, good for short NAS) vs fixed-size Length field (bounded max length, minimizes hardware branching).                                                                      |
| Scope Encoding   | Explicit per-action scope vs implicit per-NAS scope (per-NAS scope lets non-matching nodes skip the entire NAS after inspecting only the start).                                                                                        |
| NAI Encoding     | Bit catalogs (compact when many of the first N actions are active; supports optional bit-remapping) vs fixed-width opcodes (compact when 1-2 actions are active out of a large action space).                                           |
| PSD First Nibble | Must coordinate with RFC 9790 Post-Stack First Nibble rules (`0x0` PW/DetNet CW, `0x1` ACH, `0x4`/`0x6` legacy IP ECMP heuristics, `0x5` BIER).                                                                                         |

### Mandatory Elements for Defining Any Network Action (Section 5)

Every specification defining a concrete Network Action MUST specify: (1) **Name**, (2) **Network Action Indicator** (bit position or opcode), (3) **Scope**, (4) **State** (whether router state is mutated and side effects), (5) **Required/Optional**, (6) **In-Stack Data** (LSE count, encoding, and how variable length is parsed without implementing the action), and (7) **Post-Stack Data** (encoding and unimplemented variable-length parsing). Every MNA solution MUST define a deterministic execution order including private network actions.

## 4. Security Considerations and Conformance Checks

- **Link & Boundary Protection**: Link-level security (e.g., IEEE 802.1AE MACsec) protects sensitive MNA fields from link observation; MPLS edge filtering MUST block untrusted external MPLS/MNA packets.
- **Carrier's Carrier Exposure**: Simply pushing outer MPLS labels over a customer MPLS packet can expose customer MNA sub-stacks to carrier forwarders. Valid mitigations are: (a) reject MNA from untrusted networks, or (b) fully encapsulate with an imposed carrier BoS bit.
- **Explicitly Rejected Mitigation**: Pushing extra labels merely to push customer MNA below an assumed RLD is **unsafe** and rejected because conservative RLD values can still expose customer MNA to hardware with deeper lookahead.
- **Conformance Checks**:
  1. Verify `S` bit semantics are never altered inside a NAS.
  2. Verify RLD selection strictly follows Link RLD -> Node RLD -> non-zero Node ERLD (IGP MSD-Type `3`).
  3. Verify every defined MNA action includes all 7 mandatory Section 5 fields and deterministic ordering.
  4. Verify untrusted inter-domain MNA is rejected or isolated behind a carrier BoS rather than hidden via label padding.
