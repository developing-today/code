# RFC 9714: Encapsulation for MPLS Performance Measurement with the Alternate-Marking Method

## Metadata

- **RFC:** 9714
- **Title:** Encapsulation for MPLS Performance Measurement with the Alternate-Marking Method
- **Published:** February 2025
- **Authors:** W. Cheng (Ed.), X. Min (Ed.), T. Zhou, J. Dai, Y. Peleg
- **Status:** Proposed Standard (Internet Standards Track; MPLS WG expects to move to Historic once MNA-based PM encapsulation is published as an RFC)
- **Stream / Working Group:** IETF / Multiprotocol Label Switching (MPLS) / Routing Area (RTG)
- **DOI:** `https://doi.org/10.17487/RFC9714`
- **Canonical Source:** `https://www.rfc-editor.org/info/rfc9714/`
- **Story / Programme Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Lifecycle Context

RFC 9714 specifies an MPLS label-stack encapsulation for flow-based packet loss, delay, and jitter measurement using the Alternate-Marking Method (RFC 9341) and MPLS flow identification principles (RFC 8372). It supports intermediate-node monitoring and flow identification at both the MPLS transport layer (LSP / SR Policy) and the MPLS service layer (PW / VPN VC label).

Note on evolution: The MPLS Working Group has agreed that RFC 9714 will transition to Historic status once an MPLS Network Actions (MNA, RFC 9613) encapsulation for Alternate-Marking PM is published as an RFC.

## 2. Wire Format: Flow-Based PM Encapsulation (Section 3)

The encapsulation consists of three 32-bit MPLS label stack entries: a Composite Special Purpose Label (cSPL = Extension Label `15` + Flow-ID Label Indicator `18`) followed by the Flow-ID Label (FL):

```text
 0                   1                   2                   3
 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|         Extension Label (15)          | TC  |S|      TTL      |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|     Flow-ID Label Indicator (18)      | TC  |S|      TTL      |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
|             Flow-ID Label             |L|D|T|S|      TTL      |
+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+-+
```

### 2.1 Normative Field Rules

- **Extension Label (XL, value `15`) and Flow-ID Label Indicator (FLI, eSPL value `18`):**
  - Together form a cSPL per RFC 9017.
  - `TC` and `TTL` of both XL and FLI MUST match the `TC` and `TTL` of the label immediately preceding XL.
  - `S` (Bottom of Stack, BoS) bit of both XL and FLI MUST be `0`. If a node processes an XL or FLI with `S == 1`, it MUST discard the packet and MAY log an error.
- **Flow-ID Label (FL, 20-bit label field):**
  - Uniquely identifies the measured flow within the administrative domain (1-to-1 mapping).
  - MUST NOT use any value in the reserved label space (`0-15`, RFC 3032).
  - `TTL` MUST be `0` to prevent accidental forwarding use.
  - `S` (BoS) bit is `1` if and only if the FL is placed at the bottom of the MPLS label stack.
  - Preceded by its cSPL, FL may be placed in the middle or at the bottom of the stack, MUST NOT be at the top of the stack, and MAY appear multiple times in a stack.
- **Repurposed 3-bit `TC` Field on FL (`L|D|T`):**
  - **L (Loss) bit:** Colors packets for packet-loss measurement (`1` = color 1, `0` = color 0).
  - **D (Delay) bit:** Colors packets for delay/jitter measurement (`1` = marked for delay measurement).
  - **T (Type) bit:** Measurement scope (`1` = edge-to-edge measurement; `0` = hop-by-hop measurement).

## 3. Label Stack Placement Layouts (Section 3.1)

1. **MPLS Transport Layer (Figure 2):** `[LSP Label] -> [XL(15)] -> [FLI(18)] -> [FL] -> [Application Label (BoS=1)] -> [Payload]`.
   - **PHP Interaction:** Because nodes MUST pop `XL + FLI + FL` when popping the preceding forwarding label, Penultimate Hop Popping (PHP, RFC 3031 Section 3.16) excludes the egress LSR from measurement. PHP SHOULD be disabled unless the penultimate LSR supports RFC 9714 and excluding the egress LSR is acceptable.
2. **MPLS Service Layer (Figure 3):** `[LSP Label] -> [Application/VC Label] -> [XL(15)] -> [FLI(18)] -> [FL (BoS=1)] -> [Payload]`.
3. **Combined Transport and Service Layers (Figure 4):** One `XL + FLI + FL` triple beneath the LSP label and a second beneath the Application/VC label. The two FL values MUST be distinct and are independent (different flows may share transport or service labels).

## 4. Forwarding Plane Procedures (Section 4)

- **Ingress Node:** Inserts `XL`, `FLI`, and `FL` into the stack and sets the Flow-ID value, `L` bit, `D` bit, and `T` bit.
- **Processing Nodes:**
  - When `T == 1` (edge-to-edge): only ingress and egress nodes process the FL.
  - When `T == 0` (hop-by-hop): all MPLS nodes along the LSP inspect beyond the top forwarding label, locate FL via `XL + FLI`, and export telemetry (Flow-ID, block counters, timestamps) to the external NMS/controller.
- **Popping / Decapsulation:**
  - Any processing node popping the preceding forwarding label MUST also pop `XL`, `FLI`, and `FL`.
  - The egress node MUST pop the entire MPLS label stack with no new decapsulated-payload processing.

## 5. Flow-ID Allocation, FLC/FRLD, and ECMP (Sections 5--7)

### 5.1 Flow-ID Allocation (Section 5)

- **Manual Trigger:** Operator inputs flow characteristics (e.g., IP 5-tuple, DSCP) to the NMS/controller, which allocates 1 or 2 unique Flow-IDs and provisions the ingress node.
- **Automatic Trigger:** Ingress node detects an entering flow and exports its characteristics via IPFIX (RFC 7011) to the NMS/controller, which allocates and provisions the Flow-ID(s).
- **Uniqueness:** The NMS/controller MUST ensure every active Flow-ID is distinct and non-redundant within the administrative domain and outside `0-15`.

### 5.2 FLC and FRLD (Section 6)

- Analogous to ELC (RFC 6790) and ERLD (RFC 8662):
  - **FLC (Flow-ID Label Capability):** Ingress MUST place each FL at a depth where the exposed node supports FLC.
  - **FRLD (Flow-ID Readable Label Depth):** Ingress SHOULD place each FL within the minimum FRLD of all on-path nodes that must read it.
  - In deep Segment Routing (SR) label stacks, implementations MAY interleave multiple identical FL triples between SID labels to remain within FRLD.

### 5.3 ECMP Impact (Section 7)

Inserting an FL into a subset of flows can alter ECMP hashing paths (analogous to Synonymous Flow Labels in RFC 8957). Operators can mitigate path divergence by using Entropy Labels (RFC 6790) or applying FL uniformly to all flows.

## 6. Security Considerations and IANA Assignment (Sections 8--9)

- **Controlled Domain Only:** Per RFC 9341 Section 7.1, RFC 9714 MUST only be deployed within controlled administrative domains.
- **Domain Boundary Filtering:** FLs MUST NOT be signaled or distributed across domain boundaries. Sending-edge boundary nodes MUST filter out packets carrying FLI leaving the domain (e.g., via ACL), and receiving-edge boundary nodes MUST drop packets carrying FLI arriving from external domains.
- **IANA Assignment:** Value `18` registered as `Flow-ID Label Indicator (FLI)` in the "Extended Special-Purpose MPLS Label Values" registry.

## 7. References

- **Normative:** RFC 2119, RFC 3031, RFC 3032, RFC 8174, RFC 9017.
- **Informative:** RFC 4026, RFC 6790, RFC 7011, RFC 8372, RFC 8662, RFC 8957, RFC 9341, RFC 9613, `draft-ietf-ippm-alt-mark-deployment-02`.
