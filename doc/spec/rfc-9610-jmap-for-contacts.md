# RFC 9610: JSON Meta Application Protocol (JMAP) for Contacts

## Document Metadata

| Field                | Value                                                                    |
| -------------------- | ------------------------------------------------------------------------ |
| RFC Number           | RFC 9610                                                                 |
| Title                | JSON Meta Application Protocol (JMAP) for Contacts                       |
| Category             | Standards Track (Proposed Standard)                                      |
| Published            | December 2024                                                            |
| Author               | N. Jenkins, Ed. (Fastmail)                                               |
| Working Group / Area | JSON Mail Access Protocol (JMAP) / Applications and Real-Time Area (ART) |
| Stream               | IETF                                                                     |
| DOI                  | 10.17487/RFC9610                                                         |
| Canonical URL        | https://www.rfc-editor.org/info/rfc9610/                                 |

## 1. Overview and Scope

RFC 9610 defines a JMAP (RFC 8620) data model and API methods for synchronizing contact data between clients and servers. An Account supporting contacts holds zero or more `AddressBook` collections, each containing zero or more `ContactCard` objects formatted as JSContact `Card` objects (RFC 9553 Section 2). Sharing permissions are managed per `AddressBook` when the server also supports JMAP Sharing (RFC 9670).

## 2. Capability URI (`urn:ietf:params:jmap:contacts`)

- In the JMAP Session `capabilities` object, `urn:ietf:params:jmap:contacts` maps to `{}`.
- In each Account's `accountCapabilities` object, `urn:ietf:params:jmap:contacts` MUST provide:
  - `maxAddressBooksPerCard: UnsignedInt|null` -- Maximum number of AddressBooks assignable to one `ContactCard` (`>= 1` or `null` for unlimited).
  - `mayCreateAddressBook: Boolean` -- `true` if and only if the user may create an `AddressBook` in this account.

## 3. `AddressBook` Data Type and Methods (Section 2)

An `AddressBook` represents a named collection of `ContactCard` objects with the following properties:

| Property       | Type                   | Normative Rules                                                                                             |
| -------------- | ---------------------- | ----------------------------------------------------------------------------------------------------------- |
| `id`           | `Id`                   | Immutable, server-set.                                                                                      |
| `name`         | `String`               | Non-empty; MUST NOT exceed 255 octets in UTF-8.                                                             |
| `description`  | `String                | null`                                                                                                       | Default `null`. Optional long-form description.                                                                      |
| `sortOrder`    | `UnsignedInt`          | Default `0`. Integer in `[0, 2^31 - 1]`; lower displays first, ties broken alphabetically by locale.        |
| `isDefault`    | `Boolean`              | Server-set. SHOULD be `true` for exactly one AddressBook; MUST NOT be `true` for more than one per account. |
| `isSubscribed` | `Boolean`              | SHOULD default `false` for shared accounts and `true` for user-created AddressBooks.                        |
| `shareWith`    | `Id[AddressBookRights] | null`                                                                                                       | Default `null`. Principal-to-rights map (RFC 9670); owning Principal MUST NOT appear. Editable only with `mayShare`. |
| `myRights`     | `AddressBookRights`    | Server-set (`mayRead`, `mayWrite`, `mayShare`, `mayDelete` booleans).                                       |

### Standard and Extended `AddressBook` Methods

- **`AddressBook/get`**: Standard RFC 8620 `/get` (`ids: null` fetches all).
- **`AddressBook/changes`**: Standard RFC 8620 `/changes`.
- **`AddressBook/set`**: Standard RFC 8620 `/set` plus two request arguments:
  - `onDestroyRemoveContents: Boolean` (default `false`): If `false`, destroying a non-empty AddressBook fails with `addressBookHasContents` `SetError`. If `true`, cards are removed from the AddressBook and destroyed if they belong to no other AddressBook.
  - `onSuccessSetIsDefault: Id|null`: On full success, attempts to mark the referenced AddressBook (or `#creationId`) as default; silently ignored if missing or forbidden by policy.
  - Users modifying `shareWith` cannot grant any right they do not hold unless the target Principal already had it (`forbidden` `SetError`).

## 4. `ContactCard` Data Type and Methods (Section 3)

A `ContactCard` is a JSContact `Card` (RFC 9553) extended with:

- `id: Id` (immutable, server-set): May differ from JSContact `uid`, but an Account MUST NOT contain two `ContactCard` objects with the same `uid`.
- `addressBookIds: Id[Boolean]`: Set of AddressBook IDs (all values MUST be `true`). Every card MUST belong to at least one AddressBook until destroyed.
- `Media.blobId: Id`: Added to JSContact `Media` objects (RFC 9553 Section 2.6.4). For `data:` URIs (RFC 2397), servers SHOULD return `blobId` + `mediaType` and omit `uri` to avoid inline Base64 overhead. Clients upload photos via RFC 8620 Section 6.1 and reference `blobId`; servers MUST reject non-image uploads used as card photos.
- **Contact groups**: Cards with `kind: "group"` list member `uid` strings in `members` (RFC 9553 Section 2.1.6), resolved across all accessible contact-capable accounts; unresolved `uid` entries SHOULD be ignored in UI display yet preserved in data.

### `ContactCard` Methods, Filtering, and Sorting

- Methods: `ContactCard/get`, `ContactCard/changes`, `ContactCard/query`, `ContactCard/queryChanges`, `ContactCard/set`, `ContactCard/copy`.
- **`FilterCondition` properties (ANDed together; empty object always matches)**: `inAddressBook`, `uid`, `hasMember`, `kind`, `createdBefore`, `createdAfter`, `updatedBefore`, `updatedAfter`, `text`, `name`, `name/given`, `name/surname`, `name/surname2`, `nickname`, `organization`, `email`, `phone`, `onlineService`, `address`, `note`.
- **Text matching rules**: Case-insensitive (`SHOULD`); matched single/double quotes denote phrase search (`"`, `'`, `\` escapes); whitespace splits tokens that must all appear; whole-word stemming MAY be used.
- **Sorting (`Comparator.property`)**: Servers MUST support `"created"` and `"updated"`, and SHOULD support `"name/given"`, `"name/surname"`, and `"name/surname2"`.

## 5. Internationalisation and Security Considerations

- **Character restrictions**: Servers MAY restrict unconstrained strings (for example, using PRECIS `FreeformClass`, RFC 8264 Section 4.3), either stripping/replacing non-printable control codes with `U+FFFD` (returning transformed properties in `/set`) or rejecting with `invalidProperties`.
- **Privacy and ACL enforcement**: Contact records are dense PII and social-graph data; servers MUST strictly enforce `AddressBookRights` ACLs and apply all core JMAP security requirements (RFC 8620).

## 6. IANA Considerations (Section 7)

- **JMAP Capabilities**: `urn:ietf:params:jmap:contacts` (`common`).
- **JMAP Data Types**: `AddressBook` (`Can Reference Blobs: No`, `Can Use for State Change: Yes`) and `ContactCard` (`Can Reference Blobs: Yes`, `Can Use for State Change: Yes`).
- **JMAP Error Codes**: `addressBookHasContents`.
- **JSContact Properties** (all `reserved`, Since Version `1.0`): `id` (Context: `Card`), `addressBookIds` (Context: `Card`), `blobId` (Context: `Media`).
