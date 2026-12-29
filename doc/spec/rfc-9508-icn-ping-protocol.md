# RFC 9508: Information-Centric Networking (ICN) Ping Protocol Specification

- **RFC**: [RFC 9508](https://www.rfc-editor.org/info/rfc9508/)
- **Title**: Information-Centric Networking (ICN) Ping Protocol Specification
- **Published**: March 2024
- **Status**: Experimental (IRTF Consensus Document)
- **Stream / Research Group**: IRTF / Information-Centric Networking Research Group (ICNRG)
- **Authors**: S. Mastorakis, D. Oran, J. Gibson, I. Moiseenko, R. Droms
- **DOI**: `10.17487/RFC9508`

## 1. Scope and Design Goals

RFC 9508 defines an Experimental Ping protocol for Information-Centric Networking (ICN) architectures, covering Content-Centric Networking (CCNx, RFC 8569 / RFC 8609) and Named Data Networking (NDN). Because ICN forwards Interests on variable-length hierarchical names without source addresses, aggregates duplicate Interests in Pending Interest Tables (PITs), and serves cached copies from Content Stores (CS), ICN Ping embeds diagnostic semantics directly in network-layer packets to:

1. Test the reachability and operational state of an ICN forwarder via its administrative name.
2. Test reachability of a producer or repository namespace prefix and discover the forwarder with local connectivity to it.
3. Detect whether a specific named object is cached in an on-path Content Store (CS) and return the caching forwarder's administrative name.
4. Measure coarse Round-Trip Time (RTT) and loss rate across a single steered path (using Path Steering, RFC 9531) or across multiple paths while preventing PIT aggregation via per-request nonces.

## 2. CCNx Packet Formats (RFC 8569 / RFC 8609)

### 2.1 Echo Request (`PT_ECHO_REQUEST = 0x05`)

- **Fixed Header**: Same fields as a CCNx Interest (`Version`, `PacketType = PT_ECHO_REQUEST (0x05)`, `PacketLength`, `HopLimit`, `Reserved`, `Flags`, `HeaderLength`), plus an optional hop-by-hop **Path Label TLV** (RFC 9531).
- **Message (`MessageType = 0x05`, `T_DISCOVERY`)**: Carries a `Name TLV` formed by appending a 64-bit `T_NONCE` typed name segment (`Type = 0x0003`, `Length = 8`; optionally URL-safe Base64 without padding per RFC 4648 Section 5) as the last segment of the target prefix. The nonce prevents PIT aggregation and matches replies to requests, and is ignored during CS lookup.

### 2.2 Echo Reply (`PT_ECHO_REPLY = 0x06`)

- **Fixed Header**: CCNx Content Object header with `PacketType = PT_ECHO_REPLY (0x06)` and hop-by-hop **Path Label TLV** (updated by each forwarder on the reverse path).
- **Message (`MessageType = 0x06`, `T_OBJECT`)**: Contains the request `Name TLV`, `PayloadType TLV` (`T_PAYLOADTYPE_DATA`), and `ExpiryTime TLV = 0` so replies are not served from network caches.
- **Payload Schema (`T_PAYLOADTYPE_DATA`)**:
  1. `Sender's Name TLV` (forwarder administrative name, enabling follow-up queries via tools like CCNinfo, RFC 9344).
  2. `Sender's Signature TLV` (forwarder signature over its own name, CCNx `ValidationPayload` structure).
  3. `Echo Reply Code TLV`: return code from the `CCNx Echo Reply Codes` registry.

### 2.3 CCNx Echo Reply Codes

| Value  | Name                        | Triggering Condition                                                             |
| ------ | --------------------------- | -------------------------------------------------------------------------------- |
| `0x01` | `T_ECHO_RETURN_FORWARDER`   | Target base name matched a forwarder's administrative name                       |
| `0x02` | `T_ECHO_RETURN_APPLICATION` | Target base name matched (LNPM) a FIB entry pointing to a local application face |
| `0x03` | `T_ECHO_RETURN_OBJECT`      | Target base name matched a Content Object residing in the forwarder's CS         |

## 3. NDN Packet Formats

### 3.1 Echo Request (NDN Interest)

```text
EchoRequest = INTEREST-TYPE TLV-LENGTH Name MustBeFresh Nonce ApplicationParameters?
```

- **Name**: Target prefix + nonce value + `"ping"` (`KeywordNameComponent`) + optional `ParametersSha256DigestComponent` when `ApplicationParameters` is present.
- **Cache Bypass**: Carries `MustBeFresh` (paired with `FreshnessPeriod = 1` on replies) to avoid returning stale cached replies.
- **Path Steering**: MAY carry a Path Label TLV in NDNLPv2 (RFC 9531).

### 3.2 Echo Reply (NDN Data)

```text
EchoReply     = DATA-TLV TLV-LENGTH Name MetaInfo Content Signature
MetaInfo      = META-INFO-TYPE TLV-LENGTH ContentType(=0) FreshnessPeriod(=1)
EchoReplyCode = ECHOREPLYCODE-TLV-TYPE TLV-LENGTH 2*OCTET
```

- **Content**: Contains `Sender's Name` (NDN Name TLV) and `EchoReplyCode` (using the same codes as CCNx). No inner signature TLV is required because every NDN Data packet carries a top-level producer `Signature`.

## 4. Forwarder and Client Operation

### 4.1 Forwarder Processing

1. Extract the base name by stripping the trailing `T_NONCE` segment (and in NDN, the `"ping"` keyword and any `ParametersSha256DigestComponent`).
2. Originate an Echo Reply downstream (with forwarder name, signature, matching Echo Reply Code, and initially null Path Label TLV) if any terminal condition holds:
   - Base name exactly matches one of the forwarder's administrative names (`0x01`).
   - Base name exactly matches a Content Object in the CS (`0x03`), unless the client suppressed CS-hit replies.
   - Base name matches via Longest Name Prefix Match (LNPM) a FIB entry whose outgoing face is a local application (`0x02`).
3. Otherwise, create a PIT entry and forward upstream using the Path Label TLV (if present) and FIB LNPM lookup. If no valid next hop exists, send CCNx `InterestReturn` ("No Route") or NDN network `NACK` downstream.
4. On the reverse path, match incoming Echo Replies to PIT entries and update the Path Label TLV at each hop to record next-hop selection.

### 4.2 Client (Consumer) Operation (Informative Appendix A)

- Sends Echo Requests with a fresh nonce and Interest Lifetime per probe, omitting Path Label TLV on the first probe (or to explore alternate paths) and echoing the returned Path Label TLV on subsequent probes to measure a single path consistently.
- Suppresses CS-hit replies via CCNx `Content Object Hash Restriction TLV = 0` or NDN exclude filter selector.
- Verifies the forwarder's signature on both the reply message and the sender's name before trusting the reported identity.

## 5. Locally Scoped Namespaces

For targets in locally scoped namespaces not directly routable from the client's network, RFC 9508 specifies two approaches:

1. **NDN Link Object**: Client attaches a producer-signed Link Object containing routable delegation prefixes; the border forwarder removes the Link Object once the target name becomes locally routable, while PIT state follows the original Interest name.
2. **Prefix Prepending and Rewriting**: Client prepends a routable prefix; the border forwarder strips the prefix on ingress (when matching an adjacent region and the remaining name is locally routable) and re-prepends it on returning replies.

## 6. Security and IANA Considerations

- **Reflection Attacks**: Forwarders generating CCNx Echo Replies MUST sign the `Sender's Name` in the payload (or include a signed Link Object) to prevent compromised forwarders from redirecting administrative traffic to a victim.
- **PIT Exhaustion / Interest Flooding**: Per-request nonces prevent PIT aggregation and can be abused for PIT DoS; prefix-rewriting on border forwarders can amplify state exhaustion.
- **Forwarder Probing**: Echo probes can enable an ICN analogue of port knocking to fingerprint forwarder implementations.
- **IANA Registrations**:
  - `CCNx Packet Types` (RFC 8609): `0x05` (`PT_ECHO_REQUEST`), `0x06` (`PT_ECHO_REPLY`).
  - `CCNx Name Segment Types` (RFC 8609): `0x0003` (`T_NONCE`).
  - New registry `CCNx Echo Reply Codes` (Specification Required, RFC 8126): `0x01` (`T_ECHO_RETURN_FORWARDER`), `0x02` (`T_ECHO_RETURN_APPLICATION`), `0x03` (`T_ECHO_RETURN_OBJECT`).

## 7. References

- [RFC 9508](https://www.rfc-editor.org/info/rfc9508/): Information-Centric Networking (ICN) Ping Protocol Specification
- RFC 4648: The Base16, Base32, and Base64 Data Encodings
- RFC 8126: Guidelines for Writing an IANA Considerations Section in RFCs
- RFC 8569: Content-Centric Networking (CCNx) Semantics
- RFC 8609: Content-Centric Networking (CCNx) Messages in TLV Format
- RFC 8793: ICN: CCNx and NDN Terminology
- RFC 9344: CCNinfo: Discovering Content and Network Information in Content-Centric Networks
- RFC 9531: Path Steering in Content-Centric Networking (CCNx) and Named Data Networking (NDN)
