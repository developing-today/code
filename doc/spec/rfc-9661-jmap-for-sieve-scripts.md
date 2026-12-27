# RFC 9661: The JSON Meta Application Protocol (JMAP) for Sieve Scripts

## Document Metadata

| Field                | Value                                                                    |
| -------------------- | ------------------------------------------------------------------------ |
| RFC Number           | RFC 9661                                                                 |
| Title                | The JSON Meta Application Protocol (JMAP) for Sieve Scripts              |
| Category             | Standards Track (Proposed Standard)                                      |
| Published            | September 2024                                                           |
| Author               | K. Murchison (Fastmail US LLC)                                           |
| Working Group / Area | JSON Mail Access Protocol (JMAP) / Applications and Real-Time Area (ART) |
| Stream               | IETF                                                                     |
| DOI                  | 10.17487/RFC9661                                                         |
| Canonical URL        | https://www.rfc-editor.org/info/rfc9661/                                 |

## 1. Overview and Scope

RFC 9661 defines a JMAP (RFC 8620) data model and API methods for managing Sieve email filtering scripts (RFC 5228) on a mail server. The model is designed to interoperate cleanly with ManageSieve (RFC 5804) so servers can expose the same script store over both protocols.

## 2. Capability URI (`urn:ietf:params:jmap:sieve`)

- **Session `capabilities` object**: MUST include `implementation: String` (name and version of the Sieve implementation).
- **Account `accountCapabilities` object**: MUST include:
  - `maxSizeScriptName: UnsignedInt` -- Maximum script name length in octets; MUST be `>= 512` (for ManageSieve compatibility).
  - `maxSizeScript: UnsignedInt|null` -- Maximum script size in octets (`null` = unlimited).
  - `maxNumberScripts: UnsignedInt|null` -- Maximum script count per account (`null` = unlimited).
  - `maxNumberRedirects: UnsignedInt|null` -- Maximum Sieve `redirect` actions executed in a single evaluation (`null` = unlimited).
  - `sieveExtensions: String[]` -- Case-sensitive list of supported Sieve `require` capability strings.
  - `notificationMethods: String[]|null` -- Supported URI schemes for Sieve `enotify` (RFC 5435), or `null`.
  - `externalLists: String[]|null` -- Supported URI schemes for Sieve `extlists` (RFC 6134), or `null`.

## 3. `SieveScript` Data Type (Sections 2.1-2.2)

| Property   | Type      | Normative Rules                                                                                                                 |
| ---------- | --------- | ------------------------------------------------------------------------------------------------------------------------------- |
| `id`       | `Id`      | Immutable, server-set.                                                                                                          |
| `name`     | `String   | null`                                                                                                                           | Optional, unique per account. If non-null, Net-Unicode (RFC 5198), `>= 1` char, `<= maxSizeScriptName` octets. MUST reject `U+0000-U+001F`, `U+007F-U+009F`, `U+2028`, and `U+2029`. |
| `blobId`   | `Id`      | Blob ID of the raw UTF-8 Sieve script (`>= 1` char), uploaded/downloaded via RFC 8620 Sections 6.1-6.2 or JMAP Blob (RFC 9404). |
| `isActive` | `Boolean` | Server-set, default `false`. At most one script per account may be active at a time.                                            |

Scripts MUST NOT `require` extensions absent from `sieveExtensions` (unless guarded inside an `ihave` test when `ihave`, RFC 5463, is supported).

## 4. API Methods (Sections 2.3-2.6)

- **`SieveScript/get`**: Standard RFC 8620 `/get` (`ids: null` fetches all; equivalent to ManageSieve `LISTSCRIPTS`).
- **`SieveScript/set`**: Standard RFC 8620 `/set` (equivalent to `PUTSCRIPT`, `DELETESCRIPT`, `RENAMESCRIPT`, `SETACTIVE`) with two optional request arguments:
  - `onSuccessActivateScript: Id` -- Activates the named script (or `#creationId`) if and only if all operations succeed, deactivating any prior active script; invalid/missing IDs MUST be ignored without error.
  - `onSuccessDeactivateScript: Boolean` -- If `true`, deactivates the active script on full success. If both arguments are present, `onSuccessDeactivateScript` MUST be processed first.
  - **Destroying an active script**: MUST NOT be destroyed until deactivated in a separate `SieveScript/set` call; attempting to destroy an active script fails with `sieveIsActive`.
  - **Error codes**: `alreadyExists` (with `existingId` on duplicate name), `tooLarge` (exceeding `maxSizeScript`), `overQuota` (exceeding `maxNumberScripts` or storage quota; see RFC 9425), `invalidSieve` (grammar or unsupported `require` violation; `description` SHOULD include at least the line number of the first error), and `sieveIsActive`.
- **`SieveScript/query`**: Standard RFC 8620 `/query`. `FilterCondition` supports `name: String` (substring match) and `isActive: Boolean`. Sorting MUST support `name` and `isActive`.
- **`SieveScript/validate`**: Takes `accountId` and `blobId`; returns `accountId` and `error: SetError|null` (`invalidSieve` or `null`) without storing the script (equivalent to ManageSieve `CHECKSCRIPT`).

## 5. Compatibility with JMAP `VacationResponse` (Section 4)

If a server stores the JMAP Mail `VacationResponse` (RFC 8621 Section 8) as a Sieve script alongside user scripts:

- MUST allow fetching it via `SieveScript/get` and activating/deactivating it via `onSuccessActivateScript`.
- MUST NOT allow destroying or updating its content via `SieveScript/set` (MUST reject with `forbidden` `SetError`).

## 6. Security and IANA Considerations (Sections 5-6)

- **Untrusted script input**: Parsers MUST treat Sieve content as untrusted data, failing gracefully on malformed syntax and guarding against resource exhaustion (oversized strings, lists, or command blocks).
- **IANA registrations**:
  - JMAP Capability: `urn:ietf:params:jmap:sieve` (`common`).
  - JMAP Data Type: `SieveScript` (`Can Reference Blobs: Yes`, `Can Use for State Change: Yes`).
  - JMAP Error Codes: `invalidSieve`, `sieveIsActive`.
