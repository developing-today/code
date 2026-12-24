# Research Supplement: RFC 9219 -- S/MIME Signature Verification Extension to JMAP

- **Batch**: `21513-b399` (Track C, cells `C529-C531`)
- **Primary Source**: A. Melnikov, "S/MIME Signature Verification Extension to the JSON Meta Application Protocol (JMAP)," RFC 9219, Proposed Standard, April 2022 (DOI: `10.17487/RFC9219`): <https://www.rfc-editor.org/info/rfc9219/>

## 1. Capability Advertisement (`urn:ietf:params:jmap:smimeverify`)

RFC 9219 extends JMAP for Mail (RFC 8621) so servers can return S/MIME (RFC 8551) signature verification results directly in email metadata without forcing clients to download `multipart/signed` (RFC 1847) or CMS payloads. Supporting servers MUST advertise `"urn:ietf:params:jmap:smimeverify": {}` in both the JMAP Session `capabilities` object and each account's `accountCapabilities` object.

## 2. Verification Properties, Caching, and Trust Model

- **Deferred Delivery-Time Status**: `smimeStatusAtDelivery` need not be computed eagerly at mail delivery time; a server may defer calculation until explicitly requested by a client, after which the computed value is retained for future requests.
- **Error Diagnostics**: `smimeErrors` exposes structured verification failure details when S/MIME validation encounters one or more errors.
- **DoS Mitigation & Trust Boundary**: Because repeated cryptographic verification can exhaust CPU, RFC 9219 RECOMMENDS caching signature verification results for up to 24 hours. Using this extension requires the JMAP client to trust the server's S/MIME verification implementation and trust store (for example, when both client and server are operated by the same organization).

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the RFC 9219 URL resolves.
