# Research Supplement: RFC 9610 -- JSON Meta Application Protocol (JMAP) for Contacts

- Track: Track C (`C508-C510`)
- Batch: `21513-b383`
- Primary Source: Neil Jenkins, _JSON Meta Application Protocol (JMAP) for Contacts_, IETF RFC 9610 (Proposed Standard, December 2024).
- Reference URL: https://www.rfc-editor.org/info/rfc9610/

## 1. Protocol Position and Capability Discovery

RFC 9610 defines a JSON-based data model and synchronization API for contact data built on top of core JMAP (RFC 8620). Compared with CardDAV (which layers XML-based WebDAV extensions over vCard), JMAP for Contacts unifies transport and payload representation in JSON using the JSContact Card format (RFC 9553).

Support is advertised in the JMAP Session object's `capabilities` map via the capability URI:

- `urn:ietf:params:jmap:contacts` (empty object in session capabilities; per-account capabilities carry limits such as `maxAddressBooksPerCard` and `mayCreateAddressBook`).

## 2. Core Data Types and Invariants

An account supporting the contacts data model manages two primary object types:

1. **`AddressBook`**: A named collection of `ContactCard` objects with a server-set immutable `id`, user-visible `name`, and per-address-book sharing/ACL controls when paired with JMAP Sharing (RFC 9670).
2. **`ContactCard`**: Represents a person, company, entity, or group of entities in JSContact Card format (RFC 9553, Section 2).
   - **Membership Invariant**: Each `ContactCard` includes `addressBookIds` (`Id[Boolean]`, values `true`) and `MUST` belong to at least one `AddressBook` at all times until destroyed.
   - **Groups and Sharing Visibility**: A card with `kind: "group"` references member contacts by UID. If sharing permissions are revoked on a member's `AddressBook`, its UID cannot be resolved and it disappears from the group view until access is restored.
   - **Media Blobs**: When creating or updating a `ContactCard`, clients may supply a JMAP `blobId` instead of a `uri` on a `Media` object (with `mediaType` set).

## 3. Method Semantics and Search Behavior

- **Standard JMAP Methods**: Supports standard core JMAP operations (`ContactCard/get`, `ContactCard/changes`, `ContactCard/set`, `ContactCard/query`, `AddressBook/get`, `AddressBook/set`).
- **Server Normalization vs. Rejection**: On `/set`, a server may transform submitted contact properties as long as changed fields are returned in the response per RFC 8620 Section 5.3, or reject invalid mutations with an `invalidProperties` `SetError`.
- **Tokenized Text Search**: Outside quoted phrases, whitespace divides search tokens that must all match the contact; servers may apply whole-word stemming (e.g., matching `"buses"` for `"bus"` without matching `"business"`).
- Primary Source: Neil Jenkins, *JSON Meta Application Protocol (JMAP) for Contacts*, IETF RFC 9610 (Proposed Standard, December 2024).
