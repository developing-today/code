# RFC 9670: JSON Meta Application Protocol (JMAP) Sharing

## Metadata

- **RFC**: [RFC 9670](https://www.rfc-editor.org/info/rfc9670/)
- **Title**: JSON Meta Application Protocol (JMAP) Sharing
- **Status**: Proposed Standard (Internet Standards Track)
- **Updates**: RFC 8620 (The JSON Meta Application Protocol)
- **Published**: November 2024
- **Author / Editor**: N. Jenkins, Ed.
- **Working Group**: JSON Mail Access Protocol (JMAP), Applications and Real-Time Area (ART)
- **DOI**: `https://doi.org/10.17487/RFC9670`
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Overview and Scope

RFC 9670 defines a uniform data model and capability framework for sharing data between entities in the JSON Meta Application Protocol (JMAP, RFC 8620). It introduces two JMAP data types -- `Principal` (representing individuals, groups, locations, resources, or other entities) and `ShareNotification` (notifying users when their access rights change) -- along with two capability URIs and three mandatory properties (`isSubscribed`, `myRights`, `shareWith`) that domain-specific JMAP data specifications adopt to support consistent sharing. RFC 9670 intentionally leaves domain-specific permission granularity and directory-backed Principal lifecycle management to domain specifications and implementations.

## 2. Subscription Semantics and Session Filtering (Updates RFC 8620)

Permissions control access eligibility, whereas subscriptions control active client presentation (Section 1.4):

- **Session `accounts` Filtering**: For servers implementing RFC 9670, the JMAP Session object (RFC 8620 Section 2) MUST include an Account in `accounts` **only** if either (a) the user is subscribed to at least one record in that Account, or (b) the Account belongs to the user.
- **`StateChange` Filtering**: `StateChange` events (RFC 8620 Section 7.1) SHOULD only be sent for subscribed data and MUST NOT be sent for any Account where the user has zero subscribed records, unless that Account belongs to the user.
- **Discovery Before Subscription**: Users discover accessible Accounts (including unsubscribed ones) via `Principal/query` and `Principal/get`, where each `Principal` object lists all accessible Accounts for that Principal in its `accounts` map.
- **Server Rejection**: A server MAY reject a user's attempt to subscribe to specific resources even when the user holds access permission (for example, a location calendar).

## 3. Capabilities Object Extensions (Section 1.5)

| Capability URI                          | Scope                                                                | Value Schema                                                                                                                                                                                                                                            |
| :-------------------------------------- | :------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `urn:ietf:params:jmap:principals`       | Session `capabilities` and Account `accountCapabilities`             | In Session `capabilities`: `{}` (empty object). In Account `accountCapabilities`: `{ "currentUserPrincipalId": Id \| null }` identifying the Principal corresponding to the authenticated user in that Account.                                         |
| `urn:ietf:params:jmap:principals:owner` | Account `accountCapabilities` ONLY (never in Session `capabilities`) | `{ "accountIdForPrincipal": Id, "principalId": Id }` linking an owned Account back to the Account holding its owning `Principal` object and that Principal's `id`. Omitted for Accounts not owned by a Principal (e.g., a directory Principal Account). |

## 4. The `Principal` Data Type (Section 2)

A `Principal` represents a collaborative entity in a JMAP Account.

### 4.1 Properties

- `id`: `Id` (immutable; server-set) -- Unique identifier of the Principal.
- `type`: `String` -- MUST be one of `"individual"`, `"group"`, `"resource"`, `"location"`, or `"other"`.
- `name`: `String` -- Display name (e.g., `"Jane Doe"` or `"Room 4B"`).
- `description`: `String|null` -- Optional longer description.
- `email`: `String|null` -- Optional email conforming to RFC 5322 Section 3.4.1 `addr-spec` syntax.
- `timeZone`: `String|null` -- Optional IANA Time Zone Database name (e.g., `"Australia/Melbourne"`).
- `capabilities`: `String[Object]` (server-set) -- Map of JMAP capability URIs to domain-specific Principal metadata.
- `accounts`: `Id[Account]|null` (server-set) -- Map of Account `id` to `Account` object for every Account belonging to this Principal that the user can access, or `null` if none.

### 4.2 Standard Methods

- `Principal/get` (RFC 8620 Section 5.1)
- `Principal/changes` (RFC 8620 Section 5.2) -- Directory-backed servers unable to track deltas return `cannotCalculateChanges`.
- `Principal/set` (RFC 8620 Section 5.3) -- Servers MUST reject disallowed changes with a `forbidden` SetError. Servers supporting updates via JMAP SHOULD permit users to update `name`, `description`, and `timeZone` on the Principal matching `currentUserPrincipalId`.
- `Principal/query` (RFC 8620 Section 5.5) -- `FilterCondition` supports optional AND-combined properties:
  - `accountIds`: `String[]` (matches if any id is a key in `accounts`)
  - `email`: `String` (substring match on `email`)
  - `name`: `String` (substring match on `name`)
  - `text`: `String` (substring match on `name`, `email`, or `description`)
  - `type`: `String` (exact match)
  - `timeZone`: `String` (exact match)
  - Text `"contains"` matches SHOULD be simple substring matches.
- `Principal/queryChanges` (RFC 8620 Section 5.6) -- May return `cannotCalculateChanges`.

## 5. The `ShareNotification` Data Type (Section 3)

`ShareNotification` records changes to a user's access permissions on a shared object and is stored in the same Account as the Principals. Notifications are strictly server-created; users can only dismiss (destroy) them.

### 5.1 Lifecycle Rules

- Servers SHOULD create a `ShareNotification` whenever a user's permissions on an object change, and MAY suppress notifications for group Principal changes when excessive.
- Servers MAY cap stored notifications per user (evicting the oldest on overflow), MAY coalesce multiple changes to the same object, and MAY expire stale notifications.

### 5.2 Properties (All Immutable, Server-Set)

- `id`: `String` -- Notification identifier.
- `created`: `UTCDate` -- Creation timestamp.
- `changedBy`: `Entity` -- `{ "name": String, "email": String|null, "principalId": Id|null }`.
- `objectType`: `String` -- Registered JMAP Data Type name (e.g., `"Calendar"`, `"Mailbox"`).
- `objectAccountId`: `Id` -- Account containing the shared object.
- `objectId`: `Id` -- Identifier of the shared object.
- `oldRights`: `String[Boolean]|null` -- User's `myRights` before the change.
- `newRights`: `String[Boolean]|null` -- User's `myRights` after the change.
- `name`: `String` -- Snapshot of the object's display name at notification time (so users whose access was revoked can still identify the object).

### 5.3 Standard Methods

- `ShareNotification/get`, `ShareNotification/changes`, `ShareNotification/queryChanges` (standard RFC 8620 methods).
- `ShareNotification/set` -- **Destroy only**; any `create` or `update` attempt MUST be rejected with a `forbidden` SetError.
- `ShareNotification/query` -- `FilterCondition` supports optional AND-combined `after: UTCDate|null` (inclusive), `before: UTCDate|null` (exclusive), `objectType: String` (exact), and `objectAccountId: Id` (exact). Sorting by `created` MUST be supported.

## 6. Framework for Shareable Data Types (Section 4)

Every shareable JMAP data type MUST define three common properties:

1. `isSubscribed`: `Boolean` -- Whether the user wants this shared resource shown in primary views (initial default on share is implementation-dependent).
2. `myRights`: `String[Boolean]` -- Map of domain-specific permission names to booleans representing the requesting user's effective rights.
3. `shareWith`: `Id[String[Boolean]]|null` -- `null` if unshared; otherwise a map from Principal `id` (resolved via the owning Account's `urn:ietf:params:jmap:principals:owner` `accountIdForPrincipal`) to that Principal's granted rights map. The Principal owning the Account MUST NOT appear in `shareWith` because owner rights are implicit.

## 7. Internationalization, Security, and IANA Considerations

- **Internationalization (Section 5)**: Servers MAY restrict allowed Unicode code points in unconstrained `String` fields (e.g., using PRECIS FreeformClass, RFC 8264 Section 4.3), either stripping forbidden characters and returning transformed values in `/set` responses or rejecting with `invalidProperties`.
- **Security (Section 6)**:
  - _Spoofing_: Letting users edit `Principal.name` (or `email`/`description`/`type`) enables impersonation via misspellings or Unicode homoglyphs; servers MAY forbid edits and SHOULD maintain audit logs.
  - _Unnoticed Sharing_: Brief client compromise can become persistent via silent sharing; mitigate with step-up authorization or out-of-band notifications to the sharer.
  - _Denial of Service_: Rapid permission toggling can flood `ShareNotification` storage; mitigate via coalescing, rate-limiting, and bounded retention (preferring coalescing over silently dropping security-relevant alerts).
  - _Unauthorized Principals_: Adding Principals MUST be strictly controlled to prevent accidental mis-sharing, unwanted content, or notification spam.
- **IANA Registrations (Section 7)**:
  - JMAP Capabilities: `urn:ietf:params:jmap:principals` (common) and `urn:ietf:params:jmap:principals:owner` (common).
  - JMAP Data Types: `Principal` (Blobs: No, State Change: Yes) and `ShareNotification` (Blobs: No, State Change: Yes), both under `urn:ietf:params:jmap:principals`.

## 8. Conformance Checklist

- [ ] Session `accounts` omits unsubscribed non-owned Accounts, and `StateChange` suppresses events for unsubscribed non-owned Accounts.
- [ ] `urn:ietf:params:jmap:principals` exposes `currentUserPrincipalId` per Account; `urn:ietf:params:jmap:principals:owner` appears only in `accountCapabilities`.
- [ ] `Principal` enforces the 5 enumerated `type` values and RFC 5322 `addr-spec` / IANA TZDB validation when non-null.
- [ ] `ShareNotification/set` rejects all `create`/`update` calls with `forbidden` and `ShareNotification/query` supports sorting by `created`.
- [ ] Shareable data types implement `isSubscribed`, `myRights`, and `shareWith` while excluding the Account's owning Principal from `shareWith`.
