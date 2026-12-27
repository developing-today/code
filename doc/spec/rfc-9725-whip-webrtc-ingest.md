# RFC 9725: WebRTC-HTTP Ingestion Protocol (WHIP)

## Metadata

- **RFC:** 9725
- **Title:** WebRTC-HTTP Ingestion Protocol (WHIP)
- **Published:** March 2025
- **Authors:** S. Garcia Murillo (Millicast), A. Gouaillard (CoSMo Software)
- **Status:** Proposed Standard (Internet Standards Track)
- **Updates:** RFC 8840 (SIP Trickle ICE), RFC 8842 (SDP Offer/Answer for DTLS/TLS)
- **Stream / Working Group:** IETF / WebRTC Ingest Signaling over HTTPS (WISH) / Web and Internet Transport (WIT)
- **DOI:** `https://doi.org/10.17487/RFC9725`
- **Canonical Source:** `https://www.rfc-editor.org/info/rfc9725/`
- **Story / Programme Tracking:** Refs #21513, Refs #18437, Refs #20785

## 1. Scope and Session Lifecycle (Sections 1 and 3)

WHIP defines a minimal HTTP-based signaling protocol for unidirectional WebRTC media ingestion from a **WHIP client** (browser or standalone hardware/software encoder) into a streaming service or CDN (**WHIP endpoint** / **Media server**).

```text
WHIP client                  WHIP endpoint / session       Media server
    | --- HTTP POST (SDP offer) ---> |                           |
    | <-- 201 Created (SDP answer,   |                           |
    |     Location, ETag, Link) ---- |                           |
    | =========== ICE/STUN + DTLS + SRTP (RTP/RTCP) ===========> |
    | --- HTTP PATCH (Trickle ICE / ICE restart, optional) ----> |
    | --- HTTP DELETE (Location URL) --------------------------> |
    | <-- 200 OK ----------------------------------------------- |
```

- SDP renegotiation of `m=` sections is **not supported** after the initial `POST`; only ICE updates (`PATCH`) and teardown (`DELETE`) occur on the WHIP session resource.

## 2. Core HTTP and SDP Signaling Rules (Sections 4.1--4.3)

### 2.1 Ingest Setup (`POST`) and Teardown (`DELETE`)

- **Setup:** Client sends `HTTP POST` with `Content-Type: application/sdp` and a JSEP initial SDP offer (RFC 9429 Section 5.2.1) to the WHIP endpoint URL.
  - Client SHOULD set `a=sendonly` (MAY set `a=sendrecv`; MUST NOT use `inactive` or `recvonly`).
  - Endpoint MUST return `201 Created`, `Content-Type: application/sdp` (with `a=recvonly` in the JSEP answer), a `Location` header containing the WHIP session URL, and an `ETag` header (strong entity-tag) if ICE restarts are supported.
  - Wrong media type or malformed SDP MUST be rejected with a `4xx` response (optionally with RFC 9457 Problem Details JSON).
- **CORS / Discovery:** Endpoints MUST support `OPTIONS` for CORS; `200 OK` SHOULD include `Accept-Post: application/sdp`. `GET` on WHIP endpoints and sessions MUST return a `2xx` response with no content.
- **Teardown & Consent:** Client terminates by sending `HTTP DELETE` to the `Location` URL (ignoring ETag validation). Non-graceful disconnects use STUN consent freshness (RFC 7675) and DTLS teardown; server-initiated teardown MUST revoke consent per RFC 7675 Section 5.2.

### 2.2 Trickle ICE and ICE Restarts (`PATCH`, Section 4.3)

Both Trickle ICE (RFC 8838) and ICE restarts are RECOMMENDED (OPTIONAL) and use `HTTP PATCH` (RFC 5789) with `Content-Type: application/trickle-ice-sdpfrag` (RFC 8840):

- **Trickle ICE:** Client buffers candidates until `201 Created` (and `Location` / `ETag`) arrives, then sends an aggregated `PATCH` with `If-Match: "<etag>"` containing only the offerer-tagged `m=` line of the `BUNDLE` group. Server responds `204 No Content` (no body, no `ETag`). Missing `If-Match` -> `428 Precondition Required`; stale ETag -> `412 Precondition Failed`. Server MUST gather all its own candidates before `201 Created` (no server-to-client trickling).
- **ICE Restart (updates RFC 8840):** Client sends `PATCH` with `If-Match: "*"` and updated `ice-ufrag`, `ice-pwd`, and new candidates. Rather than discarding mismatched `ufrag`/`pwd` per RFC 8840, a WHIP session treats it as an ICE restart and returns `200 OK` with `Content-Type: application/trickle-ice-sdpfrag`, a new `ETag`, new server `ice-ufrag`/`ice-pwd`, and candidates. Both sides replace remote candidate sets and preserve `ice-options`, `ice-pacing`, and `ice-lite`. If only one of Trickle ICE or ICE restart is supported, unsupported `PATCH` returns `422 Unprocessable Content`.

## 3. WebRTC Profile Constraints (Section 4.4)

1. **Bundle & Mux:** SHALL support RFC 9143 with `max-bundle` (RFC 9429) and MUST include `a=rtcp-mux-only` (RFC 8858) in every bundled `m=` section.
2. **Single MediaStream:** All `m=` sections MUST share one `msid` (RFC 8830), with at least one track and at most one track per media kind (audio/video); unsupported counts MUST return `422` or `400`.
3. **No Partial Answers:** Endpoints SHOULD reject the entire `POST` (`422` or `400`) rather than rejecting individual `m=` sections.
4. **DTLS Setup Role (updates RFC 8842):** Client SHOULD send `a=setup:actpass`, but MAY send `a=setup:active` if it only implements DTLS client role.
5. **ICE Roles:** Client MUST implement full ICE; media server SHOULD support full ICE (MAY use ICE lite if publicly reachable).

## 4. Load Balancing, STUN/TURN, Auth, Simulcast, and Extensions (Sections 4.5--4.9)

- **Redirects & Overload:** Clients SHALL support HTTP redirects on `POST`. `301` and `302` MUST NOT be used (prefer `307 Temporary Redirect`). Overload MAY return `503 Service Unavailable` with `Retry-After`.
- **STUN/TURN Configuration:** Endpoint MAY return `Link: <turn:...>; rel="ice-server"; username="..."; credential="..."` headers in `201 Created` (RFC 8288, RFC 7064, RFC 7065).
- **Authentication:** All WHIP entities MUST support HTTP auth (RFC 9110 Section 11) and **Bearer Token authentication** (`Authorization: Bearer <token>`, RFC 6750) on all requests except CORS preflight `OPTIONS`.
- **Simulcast / SVC:** Simulcast (RFC 8853) MAY be negotiated in SDP; SVC has no universal SDP negotiation.
- **Extensions:** Advertised in `201 Created` via `Link` headers whose `rel` starts with `urn:ietf:params:whip:ext`. Extensions are optional; clients MUST ignore unknown `rel` values.

## 5. Security and IANA Considerations (Sections 5--6)

- **Security:** HTTPS SHALL be used (RFC 8826, TLS 1.3 RFC 8446, DTLS 1.3 RFC 9147). Endpoints SHOULD rate-limit `POST`, `PATCH`, and `DELETE` against resource-exhaustion floods and generate unguessable WHIP session URLs using CSPRNG randomness (RFC 4086 / RFC 9562) to prevent IDOR-based unauthorized `DELETE` attacks.
- **IANA Registrations:**
  - Link Relation Type: `ice-server` (RFC 9725).
  - URN Sub-namespace: `urn:ietf:params:whip` (`https://www.iana.org/assignments/whip`), with two Specification Required registries: "WHIP URNs" (initial entry `urn:ietf:params:whip:ext`) and "WHIP Extension URNs".

## 6. References

- **Normative:** WHATWG Fetch, W3C LDP 1.0, RFC 2119, RFC 3264, RFC 3553, RFC 3986, RFC 4086, RFC 5789, RFC 6585, RFC 6750, RFC 7064, RFC 7065, RFC 7675, RFC 8174, RFC 8288, RFC 8445, RFC 8446, RFC 8489, RFC 8725, RFC 8826, RFC 8830, RFC 8838, RFC 8839, RFC 8840, RFC 8842, RFC 8853, RFC 8858, RFC 9110, RFC 9112, RFC 9143, RFC 9147, RFC 9429, RFC 9562.
- **Informative:** BCP 56 (RFC 9205), BCP 9, WHATWG HTML, W3C WebRTC, RFC 3261, RFC 6120, RFC 7826, RFC 8126, RFC 8836, RFC 9457.
