# Research Supplement: RFC 9749 VAPID in JMAP Web Push

- **Batch**: `21513-b394` (Track C, cells `C523-C525`)
- **Primary Source**: D. Gultsch, "Use of Voluntary Application Server Identification (VAPID) in JSON Meta Application Protocol (JMAP) Web Push," RFC 9749, March 2025 (<https://www.rfc-editor.org/info/rfc9749/>)

## 1. Capability Discovery (`urn:ietf:params:jmap:webpush-vapid`)

JMAP (RFC 8620) supports event notifications compatible with Web Push (RFC 8030), but many push services require application servers to authenticate every push POST via VAPID (RFC 8292). RFC 9749 bridges this gap by advertising the server's VAPID public key in the JMAP Session `capabilities` object under `urn:ietf:params:jmap:webpush-vapid`:

- **`applicationServerKey` (`String`, required)**: The server's ECDSA P-256 public key in uncompressed SEC1 / X9.62 format, base64url-encoded (RFC 7515), directly usable with the browser Push API without transformation.

## 2. Authenticated Push Delivery and Key Binding

- **Mandatory JWT Authentication**: Every HTTP `POST` sent by the JMAP server to a `PushSubscription` URL -- covering both `StateChange` events and `PushVerification` notifications -- MUST be authenticated per RFC 8292 using a JWT signed by the private key corresponding to the `applicationServerKey` advertised at the time that `PushSubscription` was created.
- **Rotation Handling**: Clients monitor JMAP Session capability updates and recreate `PushSubscription` objects when `applicationServerKey` rotates.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the RFC 9749 URL resolves.
