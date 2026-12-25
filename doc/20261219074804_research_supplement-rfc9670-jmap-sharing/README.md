# Research Supplement: RFC 9670 -- JSON Meta Application Protocol (JMAP) Sharing

- Track: Track C (`C511-C513`)
- Batch: `21513-b385`
- Primary Source: Neil Jenkins, Ed., _JSON Meta Application Protocol (JMAP) Sharing_, IETF RFC 9670 (Proposed Standard, November 2024).
- Reference URL: https://www.rfc-editor.org/info/rfc9670/

## 1. Purpose and Architectural Model

RFC 9670 standardizes a reusable sharing data model for JMAP (RFC 8620) so domain specifications (such as JMAP for Contacts in RFC 9610, calendars, or mailbox-sharing extensions) can expose uniform multi-user access control and change notifications.

In the JMAP Session object, accounts link to their owning principal via the `urn:ietf:params:jmap:principals:owner` account capability (`accountIdForPrincipal` and `principalId`).

## 2. Core Data Types

1. **`Principal`**: Represents an individual, group, location (e.g., room), resource (e.g., projector), or other collaborative entity to which rights can be assigned within an Account. Clients inspect principals via standard JMAP methods such as `Principal/get`.
2. **`ShareNotification`**: Server-created audit/notification records stored in the same Account as the Principals whenever a user's access permissions on a shared object change.
   - Users cannot create `ShareNotification` objects directly; clients dismiss them via a standard `/set` `destroy` call.
   - Servers `SHOULD` emit notifications on permission changes (with leeway to suppress noisy group-principal updates) and `MAY` enforce maximum retention counts (evicting oldest notifications) or coalesce/expire stale notifications.

## 3. Framework for Shareable Data Types

Specifications adopting RFC 9670 define three standard sharing properties on shareable collections/objects, including:

- `isSubscribed` (`Boolean`): Whether the user subscribes to display/sync the shared resource.
- A rights/share map keyed by `Principal` ID (where the owning `Principal` of the Account `MUST NOT` appear in the map because owner rights are implicit).
- Server-side mutation rules follow RFC 8620 Section 5.3: servers may normalize properties on `/set` (returning changed values) or reject invalid updates with `invalidProperties` `SetError`.
- Primary Source: Neil Jenkins, Ed., *JSON Meta Application Protocol (JMAP) Sharing*, IETF RFC 9670 (Proposed Standard, November 2024).
