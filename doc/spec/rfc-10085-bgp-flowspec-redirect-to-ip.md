# RFC 10085: BGP Flow Specification Redirect-to-IP Action

- **Status:** Proposed Standard (December 2026)
- **Authors:** J. Haas, W. Henderickx, A. Simpson (IETF IDR)
- **Protocol References:** RFC 8955 (FlowSpec IPv4), RFC 8956 (FlowSpec IPv6), RFC 5701 (IPv6-Address-Specific Extended Communities), RFC 7911 (ADD-PATHs), RFC 9117, RFC 9774
- **Canonical Reference:** https://www.rfc-editor.org/info/rfc10085/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Purpose and Scope

RFC 10085 defines a policy-based forwarding action for BGP Flow Specification (RFC 8955 and RFC 8956) that redirects or copies matching traffic directly to an IPv4 or IPv6 next-hop address without requiring L3VPN VRF provisioning (`redirect-to-VRF`).

## 2. Extended Community Encoding

Two transitive extended communities carry the Redirect-to-IP target address and copy flag:

| Address Family | Community Format                                               | Type / Sub-Type | Global Administrator         | Local Administrator (2 octets)             |
| -------------- | -------------------------------------------------------------- | --------------- | ---------------------------- | ------------------------------------------ |
| IPv4           | IPv4-Address-Specific Transitive Extended Community            | Sub-Type `0x0c` | 4-octet IPv4 target address  | 15 reserved zero bits + LSB `C` (copy) bit |
| IPv6           | IPv6-Address-Specific Transitive Extended Community (RFC 5701) | Type `0x000c`   | 16-octet IPv6 target address | 15 reserved zero bits + LSB `C` (copy) bit |

### Flag Semantics

- **`C = 0` (Redirect):** Redirect the original matching packet stream toward the target IP address.
- **`C = 1` (Copy):** Forward a copy of matching packets toward the target IP address while continuing normal forwarding of the original packet stream.
- The other 15 bits of the Local Administrator field **MUST** be set to `0` by the originator and **MUST** be ignored on receipt.

## 3. Validation Procedure (Section 2.1)

Validation applies to received Redirect-to-IP FlowSpec routes and **MAY** be disabled per EBGP session by local configuration:

1. **Standard FlowSpec Validation:** Apply baseline neighbor-AS validation per RFC 8955, RFC 8956, and RFC 9117.
2. **AS_SET Rejection (RFC 9774):** If a nonempty `AS_PATH` contains an `AS_SET` or `AS_CONFED_SET`, the Redirect-to-IP action is **invalid**.
3. **Origin-AS Match:** The origin AS of the FlowSpec route **MUST** match the origin AS of the best-match unicast route to the target IP address.
   - An empty `AS_PATH` (or local-confederation-only `AS_PATH`) matches a non-BGP route or a BGP route originated in the local AS or confederation.
   - Any mismatch renders the Redirect-to-IP action **invalid**, and it **MUST** be ignored.

## 4. Forwarding, Resolution, and Action Interactions

### 4.1 Target Resolution and ECMP

- Resolve the target IP address via longest-prefix match (LPM) in the routing/next-hop database.
- Implementations may ECMP load-share across resolved next hops or across multiple valid target addresses (including routes received via BGP ADD-PATHs, RFC 7911).
- If a target address is invalid or unreachable, the Redirect-to-IP action **MUST** be ignored.
- If a router cannot simultaneously redirect (`C = 0`) and copy (`C = 1`) for the same FlowSpec rule, it **SHOULD** prefer `C = 1` and ignore `C = 0`.

### 4.2 Interaction with Other FlowSpec Actions

- **With `redirect-to-VRF` (RFC 8955 Section 7.4):** Resolve the Redirect-to-IP target address inside the target VRF. If multiple VRF extended communities are present, select the VRF with the highest unsigned 64-bit extended community value. If the target address cannot be resolved in that VRF, fall back to `redirect-to-VRF` alone.
- **Short-Circuited Actions:** Redirect-to-IP short-circuits Traffic Rate (bytes and packets), Traffic Marking, and SFC classifier actions (RFC 9015).
- **Terminal Semantics:** Redirect (`C = 0`) is terminating (ignores `T = 1`); Copy (`C = 1`) is nonterminating.
- **Sampling and Precedence:** Traffic Sampling **MAY** still apply. Redirect-to-IP takes precedence over other FlowSpec redirection extended communities unless another specification explicitly defines otherwise.

## 5. Security and Operational Considerations

- **Traffic Concentration / DDoS:** Redirecting high-volume flows to a single IP target can overwhelm the target next hop or scrubbing appliance; operators should scope targets and monitor link utilization.
- **Silent Interception (`C = 1`):** Unauthorized `C = 1` routes could mirror traffic silently; Section 2.1 origin-AS validation is the primary control mitigating cross-AS hijacking.
- **Diagnostic Logging:** Implementations should provide rate-limited diagnostic logging for Section 2.1 validation failures, unresolved target addresses, and `C = 0` vs `C = 1` hardware conflicts.

## 6. Conformance Checklist

1. Encode IPv4 (`Sub-Type 0x0c`) and IPv6 (`Type 0x000c`) extended communities with 15 zeroed Local Administrator bits and LSB `C`.
2. Enforce Section 2.1 origin-AS and `AS_SET`/`AS_CONFED_SET` validation by default (configurable per EBGP session).
3. Ignore invalid or unreachable targets; prefer `C = 1` over `C = 0` when hardware cannot perform both.
4. Apply VRF-scoped resolution with highest-unsigned-64-bit VRF tie-breaking and fallback when combined with `redirect-to-VRF`.
