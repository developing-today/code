# Research Supplement: RFC 9539 -- Unilateral Opportunistic Encrypted Recursive-to-Authoritative DNS

- **Batch**: `21513-b278`
- **Track / Cells**: Track E (`E367`-`E369`)
- **Epic / Story**: Refs #21513, Refs #18437, Refs #20785
- **Scope**: Docs-only additive research supplement (`compiled_by_producer: false`)

## 1. Goal and Experimental Status

RFC 9539 (February 2024, Experimental; D. K. Gillmor, J. Salazar, and P. E. Hoffman, IETF DPRIVE Working Group) defines an optional, **unilateral opportunistic probing** protocol allowing recursive DNS resolvers and authoritative nameservers to encrypt recursive-to-authoritative traffic without prior out-of-band coordination or DNS signaling extensions.

Its security model defends against **passive network eavesdroppers** observing queries between recursive and authoritative servers while prioritizing zero resolution regressions, minimal bandwidth/CPU/memory overhead, and no amplification vectors.

## 2. Transport Requirements and Probing State Machine

| Parameter                   | Normative Requirement (RFC 9539)                                                                                                                                          |
| --------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Required Client Transports  | A participating recursive resolver **MUST** implement at least one of **DoT** or **DoQ** (`SHOULD` implement both).                                                       |
| DoT Endpoint                | TCP port `853` with TLS ALPN `"dot"`.                                                                                                                                     |
| DoQ Endpoint                | UDP port `853` with QUIC ALPN `"doq"`.                                                                                                                                    |
| Cleartext Fallback (`Do53`) | Traditional port 53 UDP/TCP remains the fallback whenever encrypted transport probing or session establishment fails.                                                     |
| Per-Server State Tracking   | Tracks per-authoritative-server IP (or NS/zone) state: `E-session[X]`, `E-status[X]`, `E-last-activity[X]`, and in-flight query sets (`E-queries[X]`, `Do53-queries[X]`). |

### Failure and Fallback Handling

- If an encrypted session fails while queries `Q` are pending in `E-queries[X]`, the resolver sets `E-session[X] = null`, marks `E-status[X] = fail`, and dispatches any `Q` not already active in `Do53-queries[X]` (or another encrypted transport) over `Do53` so client resolution does not stall.
- On nodes performing captive-portal detection or connectivity checks, resolvers **SHOULD** delay encrypted probes to authoritative servers until connectivity verification completes.
- Cache-warming ("prefetch") queries are natural candidates to reuse established encrypted sessions without adding extra latency to client lookups.

## 3. Production Adoption Signals

Public deployment trackers (`dnsprivacy.org`) report real-world RFC 9539 unilateral probing adoption by major recursive operators including Google Public DNS (reporting ~6% of egress traffic over ADoT) and Quad9 (enabled on PowerDNS Recursor in July 2025).

## 4. Primary Sources

- [RFC 9539: Unilateral Opportunistic Deployment of Encrypted Recursive-to-Authoritative DNS](https://www.rfc-editor.org/info/rfc9539/)
- [IETF Datatracker: draft-ietf-dprive-unilateral-probing-13](https://datatracker.ietf.org/doc/draft-ietf-dprive-unilateral-probing/13/)
- [DNS Privacy Project: ADoX Status and Deployment](https://dnsprivacy.org/adox_status_and_deployment/)
