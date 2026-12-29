# RFC 10020: Group Communication for the Constrained Application Protocol (CoAP)

## Metadata

- **Document:** RFC 10020
- **Title:** Group Communication for the Constrained Application Protocol (CoAP)
- **Status:** Proposed Standard (IETF Standards Track, CoRE Working Group)
- **Published:** November 2026
- **DOI:** `10.17487/RFC10020`
- **Canonical URL:** https://www.rfc-editor.org/info/rfc10020/
- **Authors:** E. Dijk (IoTconsultancy.nl), M. Tiloca (RISE AB)
- **Obsoletes:** RFC 7390
- **Updates:** RFC 7252, RFC 7641
- **Key Normative References:** RFC 1112, RFC 1122, RFC 4443, RFC 4944, RFC 6282, RFC 6690, RFC 6775, RFC 7252, RFC 7641, RFC 7959, RFC 7967, RFC 8075, RFC 8085, RFC 8132, RFC 8613, RFC 9052, RFC 9053, RFC 9110, RFC 9112, RFC 9175, RFC 9776, RFC 10021

## 1. Scope and Relationship to Prior RFCs

RFC 10020 replaces Experimental RFC 7390 with a Standards Track specification for one-to-many CoAP group communication over Any-Source Multicast (ASM) UDP/IP multicast (default port `5683`; DTLS unicast port `5684` MUST NOT be used for group communication). Requests are sent as Non-confirmable (NON) multicast messages; individual servers reply via UDP/IP unicast (typically NON, though clients must accept CON responses).

### 1.1 Key Updates to RFC 7252 and RFC 7641

- **Response Suppression (updates RFC 7252 Sec 8.2):** Servers SHOULD suppress error or empty responses unless application policy requires them, consistently per Response Code class; the CoAP No-Response Option (RFC 7967) can adjust suppression where explicitly permitted.
- **Token Reuse (updates RFC 7252 Sec 5.3.1):** Clients MUST wait longer than `MIN_TOKEN_REUSE_TIME = NON_LIFETIME + MAX_LATENCY + MAX_SERVER_RESPONSE_DELAY` (default `> 250s + MAX_SERVER_RESPONSE_DELAY`, or `> 500s` if unknown using a 250s estimate) before reusing a Token across group requests.
- **Caching Freshness and Validation (updates RFC 7252 Sec 8.2.1):** A client MAY serve a group request purely from cache if it knows all current CoAP group members and holds a fresh response for every member. Group `GET`/`FETCH` requests MAY now include `ETag` options for validation; servers SHOULD generate per-server unique ETags to avoid cross-server collisions.
- **Congestion Control and `DEFAULT_LEISURE` (updates RFC 7252 Sec 5.2.3/8.1/8.2/11.3):** `NSTART = 1` per CoAP group and `PROBING_RATE = 1 byte/sec` apply. Accounting for Group OSCORE overhead (`lb_Leisure = S * G / R` with `G=50, R=1000`), `DEFAULT_LEISURE` is updated to **`10 seconds`** (`S=200`) when group mode is enabled and **`6.5 seconds`** (`S=130`) when only pairwise mode is used.
- **IPv6 Multicast Scopes (updates RFC 7252 Sec 12.8):** Explicitly allows realm-local (`3`), admin-local (`4`), and global (`E`); IPv6 CoAP servers SHOULD support at least link-local (`2`), admin-local (`4`), and site-local (`5`) for All CoAP Nodes (`ff0x::fd`), plus realm-local (`3`) on 6LoWPAN nodes.
- **Multicast Observe (updates RFC 7641 Sec 3/4):** Normatively defines `Observe` in multicast `GET` and `FETCH` (RFC 8132), including leisure delays on notifications, periodic CON liveness probes, and multicast deregistration (`Observe = 1` with original Token).

## 2. Group Taxonomy and Configuration

RFC 10020 cleanly separates three orthogonal group types with arbitrary `1..N` to `1..N` relationships:

| Group Type            | Layer               | Definition & Naming                                                                                                                                                                                                  |
| --------------------- | ------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **CoAP Group**        | Network / Transport | Set of CoAP endpoints listening on `(IP multicast address, UDP port)` (default port `5683`). Named by the group URI authority component (`coap://`).                                                                 |
| **Application Group** | Application         | Set of CoAP server endpoints sharing common CoAP resources (e.g., room lights). Recommended naming: URI path segment with short delimiter (e.g., `/gp/APPNAME/res1`), or URI query/authority, or implicit context.   |
| **Security Group**    | Security            | Endpoints sharing Group OSCORE security material managed by a Group Manager. MUST NOT create a pseudo security group named `"NoSec"` (any case). Access control SHOULD NOT rely solely on security group membership. |

- **Discovery:** Performed via a CoRE Resource Directory (RFC 9176, RD-Groups) or directly via multicast `GET /.well-known/core` (with optional `rt=g.*` or `href=/gp/*` filters) to a CoAP group or All CoAP Nodes (`224.0.1.187` / `ff0x::fd`).
- **Block-Wise Transfer (Sec 3.8):** Supports `Block2` (RFC 7959) on multicast `GET`/`FETCH` with follow-up unicast or uniform-block-size group requests; `Block1` multicast is out of scope, and servers MUST ignore multicast `Q-Block2` requests (RFC 9177).
- **Proxies (Sec 3.5, 5.3):** Forward-proxies SHOULD disable group forwarding by default (returning `5.01 Not Implemented`) unless explicitly enabled and client-authorized. Reverse-proxies receiving a reused Token for a non-Observe request while a group collection window is open MUST abort the ongoing request, NOT forward the new request, and return `4.00 Bad Request`. With multiple proxies, Group OSCORE replay protection ensures each server accepts only the first copy.

## 3. Security Model: Group OSCORE vs. NoSec

- **Group OSCORE Required (Sec 5, 6.2):** Secure CoAP group communication MUST use **Group OSCORE** (RFC 10021, built on OSCORE RFC 8613 and COSE RFC 9052/9053), providing end-to-end confidentiality, integrity, replay protection (via Partial IV / Replay Window), and per-sender source authentication via digital signatures (**group mode**) or asymmetric-derived symmetric keys (**pairwise mode**).
- **NoSec Strongly Discouraged (Sec 4, 6.1):** `NoSec` mode is NOT RECOMMENDED and MUST NOT be exposed to the public Internet. It is restricted to well-defined, narrow, link-local unsecured steps (such as early onboarding/RD discovery or non-sensitive public read-only telemetry).
- **Amplification & Replay Mitigations (Sec 6.3-6.6):** Servers SHOULD challenge unauthenticated or unvalidated source addresses with `4.01 Unauthorized` + CoAP **Echo Option** (RFC 9175, inner-protected under Group OSCORE), intersperse CON notifications in multicast Observe, restrict `No-Response: 0` relaxation to authenticated clients, and avoid 6LoWPAN multi-fragment multicast packets (fitting within a single 127-byte IEEE 802.15.4 MAC frame where possible).
- **IANA:** No new IANA actions (RFC 7390's `core.gp` and `application/coap-group+json` remain registered but unused).

## 4. Conformance Checklist

- [ ] Separate CoAP group, application group, and Group OSCORE security group abstractions; never use port `5684` or a `"NoSec"` security group name.
- [ ] Enforce `MIN_TOKEN_REUSE_TIME` (`> 250s + MAX_SERVER_RESPONSE_DELAY`), `NSTART = 1`, and updated `DEFAULT_LEISURE` (`10s` group mode / `6.5s` pairwise mode).
- [ ] Support multicast `ETag` validation with per-server unique ETags and multicast `Observe` (`GET`/`FETCH`, CON liveness, `Observe=1` cancel).
- [ ] Require Group OSCORE (RFC 10021) for group communication except narrowly scoped link-local onboarding discovery, and deploy RFC 9175 Echo Option against amplification.
