# Track E Research Supplement (E901-E903): WebRTC-HTTP Ingestion Protocol (WHIP) (RFC 9725)

- **Batch**: `21513-b681` (`primary-producer-seat`)
- **Track / Items**: Track E (`E901`, `E902`, `E903`)
- **Issue Links**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: [RFC 9725 - WebRTC-HTTP Ingestion Protocol (WHIP)](https://www.rfc-editor.org/info/rfc9725/) (March 2025, Proposed Standard, updates RFC 8840 and RFC 8842, WISH WG / WIT Area, Authors: S. Garcia Murillo, A. Gouaillard, DOI: https://doi.org/10.17487/RFC9725)

## 1. E901: Core HTTP Signaling Flow and Session Lifecycle

RFC 9725 standardizes a minimal, stateless-friendly HTTP signaling protocol for unidirectional WebRTC media ingestion from encoders/broadcast clients into media servers over ICE, DTLS, and SRTP.

### Single-Round-Trip Session Setup and Teardown

1. **Offer (`HTTP POST`)**: The WHIP client sends an HTTP `POST` with `Content-Type: application/sdp` containing a JSEP (RFC 9429) SDP offer whose media sections are `sendonly` (or `sendrecv`, never `inactive` or `recvonly`) to the WHIP endpoint URL.
2. **Answer (`201 Created`)**: The WHIP server returns `201 Created` with `Content-Type: application/sdp` containing a `recvonly` SDP answer, a `Location` header pointing to the newly created **WHIP session URL**, and a strong `ETag` header whenever ICE restarts are supported.
3. **No SDP Renegotiation**: Once established, WHIP forbids adding, removing, or renegotiating `m=` media sections over the session.
4. **Teardown**: The client terminates ingest via `HTTP DELETE` to the WHIP session URL (returning `200 OK`) or via RFC 7675 ICE consent freshness revocation.
5. **Discovery, CORS, and Load Balancing**: `HTTP GET` returns 2xx with no content; `HTTP OPTIONS` supports CORS preflight and advertises `Accept-Post: application/sdp`; load balancers MUST use `307 Temporary Redirect` (never `301` or `302` so the `POST` method and SDP body are preserved) and `503 Service Unavailable` with `Retry-After` under overload.

## 2. E902: Trickle ICE, ICE Restarts, WebRTC Constraints, and Auth

### HTTP PATCH for Trickle ICE and ICE Restarts (Updates RFC 8840)

Both optional Trickle ICE and ICE restarts use `HTTP PATCH` with `Content-Type: application/trickle-ice-sdpfrag` (RFC 8840):

| Operation       | Request Precondition                                   | Server Response & Error Semantics                                                                                                                                    |
| :-------------- | :----------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Trickle ICE** | `If-Match: "<etag>"` matching current session ETag     | `204 No Content` on success; `428 Precondition Required` if `If-Match` missing; `412 Precondition Failed` on stale ETag; `422 Unprocessable Content` if unsupported. |
| **ICE Restart** | `If-Match: "*"` carrying new `ice-ufrag` and `ice-pwd` | `200 OK` with updated strong `ETag` and new server ICE candidates (updating RFC 8840).                                                                               |

### Mandatory WebRTC Profile Constraints and Extensions

- **Bundling & Muxing**: `max-bundle` (RFC 9143) and `rtcp-mux-only` (RFC 8858) are mandatory.
- **Stream Cardinality**: Single `MediaStream` (`msid`) carrying at most 1 audio track and 1 video track; partially successful SDP answers are prohibited (server rejects with `422` or `400`).
- **DTLS & ICE Roles**: Client runs full ICE; DTLS uses `setup:actpass`, or `setup:active` for DTLS-client-only hardware/software encoders (explicitly updating RFC 8842).
- **STUN/TURN Configuration**: Delivered via HTTP `Link` headers using `rel="ice-server"` with `username` and `credential` parameters.
- **Authentication, Simulcast, and Extensions**: Bearer token authentication (`Authorization: Bearer`, RFC 6750) MUST be supported; WebRTC simulcast (RFC 8853) is optional; protocol extensions are announced in `201 Created` `Link` headers under `urn:ietf:params:whip:ext`.

## 3. E903: Security Considerations and IANA Registrations

### Security Requirements (Section 5)

- **Transport Confidentiality**: HTTPS SHALL be used for all WHIP endpoint and session URL traffic to protect SDP credentials, ICE passwords, and Bearer tokens.
- **Abuse & Flooding Controls**: Servers must apply rate limiting and avalanche protection against `POST`, `PATCH`, and `DELETE` floods.
- **Unguessable Session URLs**: WHIP session URLs must incorporate CSPRNG or UUID entropy (RFC 4086 / RFC 9562) to prevent IDOR-based unauthorized session termination via `DELETE`.

### IANA Registrations (Section 6)

- **Link Relation Type**: Registered `ice-server` in the IANA Link Relations registry.
- **URN Sub-Namespace**: Registered `urn:ietf:params:whip`, establishing the `WHIP URNs` and `WHIP Extension URNs` registries under Specification Required policy with Designated Expert review coordinated on `wish@ietf.org`.
