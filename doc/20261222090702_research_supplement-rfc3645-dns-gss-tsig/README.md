# IETF RFC 3645 -- Generic Security Service Algorithm for Secret Key Transaction Authentication for DNS (GSS-TSIG)

- **Batch**: `21513-b532` (`code-producer-seat`, Track E, cells `E706-E708`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: S. Kwan, P. Garg, J. Gilroy, L. Esibov, J. Westhead, and R. Hall, "Generic Security Service Algorithm for Secret Key Transaction Authentication for DNS (GSS-TSIG)", IETF RFC 3645, October 2003 (`https://datatracker.ietf.org/doc/html/rfc3645`)

## 1. Overview and Problem Statement

Standard TSIG (RFC 2845 / RFC 8945) authenticates DNS messages using statically configured symmetric HMAC shared secrets, which scales poorly when thousands of enterprise hosts perform RFC 2136 Dynamic DNS (`UPDATE`) registrations. **RFC 3645 (GSS-TSIG)** bridges DNS `TKEY` (RFC 2930) and `TSIG` with **GSS-API (RFC 2743)** -- most commonly backed by Kerberos V5 (RFC 4121) -- so clients and authoritative DNS servers can dynamically establish authenticated security contexts using existing enterprise identity infrastructure (such as Active Directory or MIT/Heimdal Kerberos + BIND/Knot).

## 2. Security Context Establishment (`TKEY` Mode 3)

GSS-TSIG establishes a per-client-server GSS-API security context using DNS `TKEY` queries with `Mode = 3` (`GSS-API negotiation`) and `Algorithm = gss-tsig.`:

1. **Client Initiates**: Client calls `GSS_Init_sec_context()` targeting the DNS server principal (typically `DNS/<server-fqdn>@<REALM>`) with `replay_det_req_flag`, `integ_req_flag`, and `mutual_req_flag` enabled, producing an initial opaque GSS token.
2. **TKEY Query**: Client generates a unique key name (owner name of the `TKEY` RR), embeds the GSS token in `TKEY` RDATA (`Mode = 3`), and sends a DNS query (`QTYPE = TKEY`) to the server (typically over TCP due to Kerberos ticket size).
3. **Server Accepts**: Server calls `GSS_Accept_sec_context()` on the received token. If another round-trip is needed (`GSS_S_CONTINUE_NEEDED`), it returns the output token in a `TKEY` response RR; when complete (`GSS_S_COMPLETE`), the server signs the `TKEY` response itself with a `TSIG` record using the newly established context.
4. **Context Binding**: Both peers bind the completed GSS-API security context to the `TKEY` owner name with lifetime bounded by the `TKEY` inception/expiration timestamps and the underlying Kerberos ticket expiry.

## 3. Message Signing and Verification (`TSIG` with `gss-tsig`)

Once the context is established, subsequent DNS transactions (especially RFC 2136 `UPDATE` requests and zone transfers) carry a standard `TSIG` RR in the Additional section with:

- **Owner Name**: The negotiated `TKEY` key name.
- **Algorithm Name**: `gss-tsig.` (canonical wire format).
- **MAC**: Output of `GSS_GetMIC()` computed over the canonical TSIG signing input (DNS message bytes + TSIG variables, identical to RFC 2845/8945 framing).

On receipt, the verifier looks up the active GSS context by key name, validates the `Time Signed` / `Fudge` window, and invokes `GSS_VerifyMIC()`. If the context has expired or been evicted, the server returns `BADKEY` (`17`) or `BADSIG` (`16`), prompting the client to re-run `TKEY` Mode 3 negotiation.

## 4. Operational Trade-Offs and Security Considerations

| Aspect          | Behavior / Constraint                                                                                                                                                                |
| --------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Transport       | `TKEY` negotiation with Kerberos PAC/tickets frequently exceeds 512/1232 bytes; TCP is required in practice.                                                                         |
| Confidentiality | RFC 3645 provides integrity and origin authentication (`GSS_GetMIC`), **not** encryption of DNS payloads; pair with DoT/IPsec if confidentiality is needed.                          |
| Authorization   | GSS-TSIG authenticates the Kerberos principal (`GSS_Display_name`), which the DNS server maps to zone/owner update ACLs (for example, BIND `update-policy` `krb5-self` / `ms-self`). |
| Context Cleanup | Clients may explicitly delete a context via `TKEY` Mode 5 (`Key deletion`), and servers garbage-collect expired contexts to prevent state exhaustion.                                |

## 5. Verification Notes

- Docs-only additive supplement (`compiled_by_producer: false`).
- Integrator verification: check Markdown formatting, verify RFC 3645 URL (`https://datatracker.ietf.org/doc/html/rfc3645`), and confirm `TKEY` Mode 3, `gss-tsig.` algorithm name, and `GSS_GetMIC`/`GSS_VerifyMIC` semantics.
