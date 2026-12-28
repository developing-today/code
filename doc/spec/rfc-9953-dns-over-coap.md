# RFC 9953: DNS over CoAP (DoC)

## Document Metadata

- **RFC Number:** 9953
- **Title:** DNS over CoAP (DoC)
- **Category:** Proposed Standard (IETF Standards Track)
- **Working Group / Area:** Constrained RESTful Environments (CORE) / Web and Internet Transport (WIT)
- **Published:** March 2026
- **Authors:** M. S. Lenders (TU Dresden), C. Amsuss, C. Gundogan (NeuralAgent), T. C. Schmidt (HAW Hamburg), M. Wahlisch (TU Dresden and Barkhausen Institut)
- **DOI:** `10.17487/RFC9953`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc9953/
- **Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Overview and Scope

RFC 9953 specifies **DNS over CoAP (DoC)**, a standards-track transport binding for exchanging DNS messages over the Constrained Application Protocol (CoAP, RFC 7252). DoC brings encrypted, cacheable, block-wise DNS resolution to constrained IoT nodes that already implement a CoAP stack and cannot afford the memory or code footprint of HTTP/2 + TLS required by DNS over HTTPS (DoH, RFC 8484).

### Supported Scope

- **Supported DNS OPCODE:** Only standard queries (**OPCODE 0**) are defined. A DoC server receiving any unsupported OPCODE MUST return a DNS message with `RCODE = 4` (`NotImp`) inside a `2.05 Content` response.
- **Transport Security:** DoC MUST be protected using **DTLS 1.2/1.3** (RFC 6347 / RFC 9147), **TLS 1.3** (RFC 8323), or **OSCORE** (RFC 8613). **OSCORE is RECOMMENDED** (Section 5.2) because it provides end-to-end object security across untrusted CoAP forward proxies while preserving compact overhead.

## 2. IANA Registrations (Section 8)

RFC 9953 establishes three normative IANA registrations:

| Registry                    | Identifier / Value   | Meaning                                              | Section  |
| --------------------------- | -------------------- | ---------------------------------------------------- | -------- |
| CoAP Content-Formats        | **`553`**            | `application/dns-message` (mnemonic for DNS port 53) | 4.1, 8.1 |
| DNS SVCB SvcParamKeys       | **`10`** (`docpath`) | Mandatory DoC URI path for SVCB/DNR discovery        | 3.2, 8.2 |
| CoRE Resource Types (`rt=`) | **`core.dns`**       | CoAP resource discovery type for DoC endpoints       | 3.1, 8.3 |

### `docpath` SvcParamKey Wire Format (Section 3.2)

- Mandatory in SVCB / DNR records advertising a DoC service.
- Encoded as a sequence of length-prefixed path segments (`1..255` octets per segment).
- An empty (`0`-length) value encodes the root path `"/"` (which is **RECOMMENDED** as the default DoC resource path to save header bytes).
- Default port: `5684` (UDP for `alpn=co` per RFC 9952; TCP for `alpn=coap` per RFC 8323).

## 3. Message Exchange and Method Semantics (Section 4)

### Request Structure

- **Method:** CoAP **`FETCH`** (RFC 8132). Using `FETCH` allows carrying the binary DNS wire-format query in the request payload without base64 encoding overhead while remaining **safe, idempotent, and cacheable** in CoAP proxies, and natively compatible with CoAP block-wise transfers (RFC 7959).
- **Content-Format / Accept:** Request sets `Content-Format: 553` (`application/dns-message`) and SHOULD set `Accept: 553`.
- **DNS Query ID:** Clients **SHOULD** set the 16-bit DNS header `ID = 0` to maximize CoAP Cache-Key stability across clients and proxies. Servers **MUST** echo the received DNS `ID` verbatim in the response.

### Response and Error Handling (Section 4.3.1)

- **Parsable DNS Responses:** Any valid DNS response -- including `NOERROR`, `NXDOMAIN`, `NotImp`, `SERVFAIL`, or upstream timeout responses -- is returned with CoAP response code **`2.05 Content`** and `Content-Format: 553`.
- **CoAP-Level Errors:** Non-2.xx CoAP error responses (such as `4.15 Unsupported Content-Format` or `4.00 Bad Request`) **MUST NOT** carry a DNS message payload.

## 4. Caching, Max-Age, and TTL Arithmetic (Sections 4.2.2, 4.3.2)

CoAP caches use the `Max-Age` option (seconds) rather than inspecting DNS Resource Record (RR) TTLs. RFC 9953 defines strict TTL synchronization rules so cached responses remain fresh and `ETag` values remain invariant:

1. **Server Invariant:** For every RR in the DNS response, the server MUST guarantee:
   `Max-Age + RR_TTL <= upstream_TTL`
2. **Recommended Server Strategy:** Compute `min_TTL = min(RR_TTL for all RRs)`. Set CoAP `Max-Age = min_TTL` and subtract `min_TTL` from every RR's TTL before serializing the DNS payload. This keeps the DNS payload (and thus CoAP `ETag`) invariant while cached.
3. **Client Reconstruction Rule:** Upon receiving a DoC response, the client **MUST** add the response's CoAP `Max-Age` option value back to every RR's TTL before inserting records into its local DNS cache.

## 5. Advanced Operations and Proxy Architecture (Section 5)

- **CoAP Observe vs. DNS Push (Section 5.1):** Clients wishing to receive asynchronous DNS updates are **RECOMMENDED** to use **CoAP Observe** (RFC 7641) on the DoC `FETCH` resource. A DoC server MAY bridge CoAP Observe subscriptions to upstream DNS Push Notifications (RFC 8765) and unsubscribe upstream once its local observer list becomes empty.
- **No Direct DoC-to-DoH Cross-Proxy Mapping (Section 5.3):** Direct CoAP-to-HTTP translation between DoC and DoH is **NOT RECOMMENDED** due to semantic and caching mismatches; deployments SHOULD instead interpose a standard DNS forwarder.
- **Proxy Loop Prevention:** Deployments operating through CoAP proxies SHOULD enforce the CoAP `Hop-Limit` option (RFC 8768) to detect and break forwarding loops.

## 6. Unprotected Transport and Security Considerations (Sections 6, 7, 9)

- **Unprotected DoC Discouraged:** Running DoC over plain UDP without DTLS, TLS, or OSCORE is **NOT RECOMMENDED**.
- **Off-Path Spoofing Mitigation:** Because clients SHOULD set DNS `ID = 0`, unprotected DoC loses the 16-bit DNS transaction ID entropy. If unprotected DoC is ever used, the client **MUST** generate an unpredictable CoAP Token of **at least 2 bytes** (16+ bits of entropy) per request to mitigate off-path cache poisoning.
- **Privacy and Traffic Analysis:** Even under DTLS/TLS/OSCORE, packet sizes can leak queried domain lengths; implementations MAY apply EDNS(0) Padding (RFC 7830 / RFC 8467) to obscure query and response sizes.

## 7. Implementation Checklist

- [ ] Implement CoAP `FETCH` handler at `"/"` (or configured `docpath`) accepting `Content-Format: 553`.
- [ ] Echo DNS `ID` verbatim; return DNS `RCODE=4 (NotImp)` in `2.05 Content` for non-zero OPCODEs.
- [ ] Enforce `Max-Age + RR_TTL <= upstream_TTL` on servers and add `Max-Age` back to every RR TTL on clients.
- [ ] Never attach a DNS payload to non-2.xx CoAP error responses.
- [ ] Parse DNS SVCB `SvcParamKey 10 (docpath)` and advertise `rt="core.dns"` in `/.well-known/core`.
- [ ] Require DTLS, TLS, or OSCORE by default; enforce >= 2-byte random CoAP tokens if unprotected mode is explicitly enabled.

## 8. Normative and Informative References

- RFC 7252: The Constrained Application Protocol (CoAP)
- RFC 7641: Observing Resources in the Constrained Application Protocol (CoAP)
- RFC 7959: Block-Wise Transfers in the Constrained Application Protocol (CoAP)
- RFC 8132: PATCH and FETCH Methods for the Constrained Application Protocol (CoAP)
- RFC 8323: CoAP over TCP, TLS, and WebSockets
- RFC 8484: DNS Queries over HTTPS (DoH)
- RFC 8613: Object Security for Constrained RESTful Environments (OSCORE)
- RFC 8765: DNS Push Notifications
- RFC 8768: Constrained Application Protocol (CoAP) Hop-Limit Option
- RFC 9460: Service Binding and Parameter Specification via the DNS (SVCB and HTTPS Resource Records)
- RFC 9952: Application-Layer Protocol Negotiation (ALPN) ID for CoAP over DTLS
