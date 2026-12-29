# RFC 9749: Use of Voluntary Application Server Identification (VAPID) in JSON Meta Application Protocol (JMAP) Web Push

## Document Metadata

| Field                | Value                                                                                                        |
| -------------------- | ------------------------------------------------------------------------------------------------------------ |
| RFC Number           | RFC 9749                                                                                                     |
| Title                | Use of Voluntary Application Server Identification (VAPID) in JSON Meta Application Protocol (JMAP) Web Push |
| Category             | Standards Track (Proposed Standard)                                                                          |
| Published            | March 2025                                                                                                   |
| Authors              | D. Gultsch                                                                                                   |
| Working Group / Area | JMAP / Applications and Real-Time (ART)                                                                      |
| Stream               | IETF                                                                                                         |
| DOI                  | 10.17487/RFC9749                                                                                             |
| Canonical URL        | https://www.rfc-editor.org/info/rfc9749/                                                                     |

## 1. Overview and Scope

RFC 9749 defines how a JSON Meta Application Protocol (JMAP, RFC 8620) server advertises support for authenticating Web Push (RFC 8030) notifications using Voluntary Application Server Identification (VAPID, RFC 8292). Many production Web Push services require application servers to authenticate every push POST with a VAPID JWT, which in turn requires the client (user agent) to supply the server's VAPID public key when requesting a push subscription endpoint from the push service.

## 2. Capability Discovery (`urn:ietf:params:jmap:webpush-vapid`)

A JMAP server supporting RFC 9749 MUST include the capability URI `urn:ietf:params:jmap:webpush-vapid` in the `capabilities` object of the standard JMAP Session object (RFC 8620 Section 2):

```json
{
  "capabilities": {
    "urn:ietf:params:jmap:webpush-vapid": {
      "applicationServerKey": "<base64url-encoded uncompressed ECDSA P-256 public key>"
    }
  }
}
```

- **`applicationServerKey`** (`String`, REQUIRED): The server's ECDSA public key (P-256 curve per FIPS 186-5) in **uncompressed form** per SEC 1 Section 2.3.3 (compatible with X9.62) and encoded with **base64url** (RFC 7515). This format matches the W3C Push API (`applicationServerKey`) directly so browser clients can pass it without re-encoding.

## 3. Authenticated Push Delivery

Whenever the JMAP server sends a push POST to a `PushSubscription` URL, it **MUST** authenticate the request using VAPID (RFC 8292):

- Applies to **both** `StateChange` event notifications and `PushVerification` notifications.
- The server MUST sign the VAPID JWT with the private key corresponding to the `applicationServerKey` advertised in the JMAP Session object **at the time that specific `PushSubscription` was created**.

## 4. Key Rotation and Race-Condition Recovery

RFC 9749 specifies an explicit lifecycle for safe VAPID key rotation:

1. **Server rotation**: When replacing its VAPID key, the server MUST update `sessionState` (RFC 8620).
2. **Transitional grace period**: The server MAY continue sending notifications for existing subscriptions using the **old** key during a transitional period so clients have time to re-subscribe. At the end of that period (or immediately if no grace period is used), the server MUST destroy subscriptions bound to the old key.
3. **Final wake-up notification**: When destroying old subscriptions that subscribe to the `PushSubscription` data type, the server MAY send one final `StateChange` push using the old URL and old key to prompt a `PushSubscription/changes` call, whose response carries the new `sessionState` pointing to the new VAPID key.
4. **Client monitoring**: Clients MUST watch the JMAP Session object for `applicationServerKey` changes and MUST recreate their `PushSubscription` when the key changes.
5. **Creation race condition (`403 Forbidden`)**: If the server rotates its VAPID key after the client refreshes the session object but before `PushSubscription/set` executes, the server will authenticate `PushVerification` with the new key against an endpoint bound to the old key, causing the push service to reject `PushVerification` with HTTP `403 Forbidden` (RFC 8292 Section 4.2). Per RFC 8620 Section 7.2, the server **MUST NOT** retry the rejected `PushVerification`.
6. **Client recovery**: After calling `PushSubscription/set`, the client MUST verify that the returned `sessionState` corresponds to a session object whose `applicationServerKey` matches the key used to create the push endpoint. On mismatch, the client MAY destroy the failed subscription and retry creation with the new key.

## 5. IANA Registration and Security Considerations

- **IANA JMAP Capabilities Registry**: Registers `urn:ietf:params:jmap:webpush-vapid` (Intended Use: `common`, Change Controller: `IETF`, Reference: RFC 9749).
- **Security**: Advertising the public `applicationServerKey` reveals no sensitive material beyond standard JMAP (RFC 8620 Sections 8.6 and 8.7), Web Push (RFC 8030), and VAPID (RFC 8292) considerations. Clients bear responsibility for detecting key-rotation mismatches via `sessionState` because servers cannot retry `403`-rejected `PushVerification` deliveries.
