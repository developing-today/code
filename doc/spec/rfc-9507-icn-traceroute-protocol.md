# RFC 9507: Information-Centric Networking (ICN) Traceroute Protocol Specification

- **RFC**: [RFC 9507](https://www.rfc-editor.org/info/rfc9507/)
- **Title**: Information-Centric Networking (ICN) Traceroute Protocol Specification
- **Published**: March 2024
- **Status**: Experimental (IRTF Consensus Document)
- **Stream / Research Group**: IRTF / Information-Centric Networking Research Group (ICNRG)
- **Authors**: S. Mastorakis, D. Oran, I. Moiseenko, J. Gibson, R. Droms
- **DOI**: `10.17487/RFC9507`

## 1. Scope and Design Goals

RFC 9507 specifies an Experimental traceroute protocol for Information-Centric Networking (ICN) architectures, covering both Content-Centric Networking (CCNx, RFC 8609) and Named Data Networking (NDN). Unlike IP traceroute, ICN packets carry variable-length hierarchical names rather than fixed destination/source IP addresses, support stateful multi-path and multi-destination forwarding, aggregate identical Interests in Pending Interest Tables (PITs), and satisfy requests from in-network Content Stores (CS).

ICN Traceroute enables a client to:

1. Trace one or more forwarding paths toward an ICN forwarder's administrative name, an application namespace prefix, or a cached named data object.
2. Detect whether a named object is cached in an on-path Content Store (CS) and identify the caching forwarder.
3. Measure hop-by-hop transit delays while preventing PIT aggregation (via per-request nonces) and steering consecutive probes along the same or alternate paths using Path Steering (RFC 9531).

## 2. CCNx Packet Formats (RFC 8609)

### 2.1 Traceroute Request (`PT_TR_REQUEST = 0x07`)

- **Fixed Header**: Same structure as a CCNx Interest (`Version`, `PacketType = PT_TR_REQUEST (0x07)`, `PacketLength`, `HopLimit`, `Reserved`, `Flags`, `HeaderLength`), plus an optional hop-by-hop **Path Label TLV** (RFC 9531).
- **Message (`MessageType = 0x05`, `T_DISCOVERY`)**: Carries a `Name TLV` consisting of the target prefix appended with a 64-bit **Name Nonce Typed Segment TLV** (`Name_Nonce_Length = 8`, see RFC 9508; optionally URL-safe Base64 without padding per RFC 4648 Section 5). The nonce prevents PIT aggregation and matches replies to requests, and is ignored during CS lookup.

### 2.2 Traceroute Reply (`PT_TR_REPLY = 0x08`)

- **Fixed Header**: CCNx Content Object header with `PacketType = PT_TR_REPLY (0x08)` and hop-by-hop **Path Label TLV** (updated by each forwarder along the reverse path).
- **Message (`MessageType = 0x06`, `T_OBJECT`)**: Contains the request `Name TLV`, `PayloadType TLV` (`T_PAYLOADTYPE_DATA`), and `ExpiryTime TLV = 0` so replies are not served from network caches.
- **Payload Schema (`T_PAYLOADTYPE_DATA`)**:
  1. `Sender's Name TLV` (forwarder administrative name, enabling follow-up OAM queries such as CCNinfo, RFC 9344).
  2. `Sender's Signature TLV` (forwarder signature over its own name, CCNx `ValidationPayload` structure).
  3. `PT_TR_REPLY Code TLV` (`Length = 2`, 16-bit return code).

### 2.3 `PT_TR_REPLY` Return Codes

| Code | Condition Indicated                                                                          |
| ---- | -------------------------------------------------------------------------------------------- |
| `1`  | Target name matched the administrative name of a forwarder (internal management application) |
| `2`  | Target name matched a prefix served by a local application (other than forwarder management) |
| `3`  | Target name matched the name of a Content Object in a forwarder's Content Store (CS)         |
| `4`  | `HopLimit` reached `0` before reaching a terminal match                                      |

## 3. NDN Packet Formats

### 3.1 Traceroute Request (NDN Interest)

```text
TracerouteRequest = INTEREST-TYPE TLV-LENGTH Name MustBeFresh Nonce HopLimit ApplicationParameters?
```

- **Name**: Target name + nonce value + `"traceroute"` (`KeywordNameComponent`) + optional `ParametersSha256DigestComponent` when `ApplicationParameters` is present.
- **Cache Bypass**: Includes `MustBeFresh` (paired with `FreshnessPeriod = 1` on replies) because NDN has no explicit non-cacheable Data flag.
- **Path Steering**: MAY carry a Path Label TLV inside NDNLPv2 (RFC 9531).

### 3.2 Traceroute Reply (NDN Data)

```text
TracerouteReply = DATA-TLV TLV-LENGTH Name MetaInfo Content Signature
MetaInfo        = META-INFO-TYPE TLV-LENGTH ContentType(=0) FreshnessPeriod(=1)
PT_TR_REPLYCode = TRREPLYCODE-TLV-TYPE TLV-LENGTH 2*OCTET
```

- **Content**: Contains `Sender's Name` (NDN Name TLV) and `PT_TR_REPLYCode` (using the same values `1` through `4` as CCNx). No separate inner signature TLV is needed because every NDN Data packet carries a top-level `Signature`.

## 4. Forwarder and Client Operation

### 4.1 Forwarder Processing

1. Check and decrement `HopLimit`, and extract the target name by stripping the trailing Nonce segment (and in NDN, the `"traceroute"` keyword component and any `ParametersSha256DigestComponent`).
2. Check terminal conditions (forming the final reply of a session):
   - Target name matches a local administrative name of the forwarder -> Reply Code `1`.
   - Target name exactly matches an object in the forwarder's CS (unless CS-hit replies are suppressed by client) -> Reply Code `3`.
   - Target name matches via Longest Name Prefix Match (LNPM) a FIB entry whose outgoing face is a local application -> Reply Code `2`.
3. If `HopLimit > 0` and no terminal condition fired: create PIT entry and forward upstream via LNPM and optional Path Label TLV. If no valid next hop exists, send CCNx `InterestReturn` ("No Route") or NDN network `NACK` downstream.
4. If `HopLimit == 0` and no terminal condition fired: generate a traceroute reply with `PT_TR_REPLY Code = 4`, the forwarder's administrative name and signature, and an initially null Path Label TLV.
5. On the reverse path, match the reply to its PIT entry and update the Path Label TLV at each hop to encode the forwarding choice for subsequent steering.

### 4.2 Client (Consumer) Operation (Informative Appendix A)

- Iteratively sends requests starting at `HopLimit = 1, 2, ...` with a fresh nonce and Interest Lifetime per request, recording departure timestamps to compute RTT.
- Omits Path Label TLV on the initial probe (or to discover alternate paths); includes the returned Path Label TLV on subsequent probes to follow a common path.
- To suppress CS-hit replies: CCNx clients set `Content Object Hash Restriction TLV = 0`; NDN clients use the exclude filter selector.
- Verifies the forwarder's signature on the reply and sender name before trusting the identity.

## 5. Locally Scoped Namespaces

For targets in locally scoped namespaces not globally routable from the client's network, RFC 9507 describes two mechanisms:

1. **NDN Link Object**: Client attaches a producer-signed Link Object containing globally routable delegation prefixes; the border forwarder strips the Link Object once the target name becomes locally routable, while PIT state uses the original Interest name throughout.
2. **Prefix Prepending and Rewriting**: Client prepends a routable prefix to the locally scoped name; the border forwarder strips the prepended prefix on ingress (when it matches an adjacent region and the inner name is locally routable) and re-prepends it to returning replies.

## 6. Security and IANA Considerations

- **Reflection Attack Mitigation**: Forwarders generating CCNx traceroute replies MUST sign the `Sender's Name` in the payload (or include a signed Link Object) so a compromised node cannot spoof a victim forwarder's name to redirect administrative traffic.
- **On-Path Tampering**: Signing the entire reply message prevents an on-path attacker from substituting its own name and signature; swapping the request name invalidates downstream PIT state so spoofed replies do not reach the client.
- **Computation DoS Mitigation**: Reply generation and signing SHOULD be offloaded to a separate local management application on each forwarder to isolate forwarding-plane load.
- **State Amplification**: Prefix-rewriting for locally scoped namespaces requires border forwarders to maintain extra mapping state, introducing Interest-flooding amplification risk.
- **Privacy**: Traceroute requests have the same privacy characteristics as regular ICN Interests.
- **IANA Considerations**: IANA assigned `0x07` (`PT_TR_REQUEST`) and `0x08` (`PT_TR_REPLY`) in the `CCNx Packet Types` registry (RFC 8609).

## 7. References

- [RFC 9507](https://www.rfc-editor.org/info/rfc9507/): Information-Centric Networking (ICN) Traceroute Protocol Specification
- RFC 4648: The Base16, Base32, and Base64 Data Encodings
- RFC 8609: Content-Centric Networking (CCNx) Messages in TLV Format
- RFC 8793: ICN: CCNx and NDN Terminology
- RFC 9344: CCNinfo: Discovering Content and Network Information in Content-Centric Networks
- RFC 9508: Information-Centric Networking (ICN) Ping Protocol Specification
- RFC 9531: Path Steering in Content-Centric Networking (CCNx) and Named Data Networking (NDN)
