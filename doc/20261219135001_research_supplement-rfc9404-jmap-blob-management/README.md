# Research Supplement: RFC 9404 -- JMAP Blob Management Extension

- **Batch**: `21513-b397` (Track C, cells `C526-C528`)
- **Primary Sources**:
  - B. Gondwana, "JSON Meta Application Protocol (JMAP) Blob Management Extension," RFC 9404, Proposed Standard, August 2023 (DOI: `10.17487/RFC9404`): <https://www.rfc-editor.org/info/rfc9404/>
  - N. Jenkins and C. Newman, "The JSON Meta Application Protocol (JMAP)," RFC 8620: <https://www.rfc-editor.org/info/rfc8620/>

## 1. Capability and Account Limits (`urn:ietf:params:jmap:blob`)

RFC 9404 extends JMAP (RFC 8620) under the capability URI `urn:ietf:params:jmap:blob` so clients can create, read, and reverse-lookup binary blobs inline within standard JMAP method call chains rather than always requiring separate HTTP upload/download round trips. Account capability metadata advertises:

- **`maxSizeBlobSet`**: Maximum blob size in octets allowed during creation (or `null` if no limit is advertised).
- **`maxDataSources`**: Maximum number of data-source entries per `Blob/upload` creation object.
- **`supportedTypeNames`**: Data type names supported for reverse lookups via `Blob/lookup`.
- **`supportedDigestAlgorithms`**: Digest algorithms supported when requesting digest properties in `Blob/get`.

## 2. Core Methods

- **`Blob/upload` (Section 4.1)**: Creates blobs inline within a JMAP request from an array of data source objects (such as base64-encoded content or existing blob references), allowing subsequent method calls in the same request to reference newly created `blobId`s via creation-id backreferences.
- **`Blob/get` (Section 4.2)**: Retrieves raw/encoded blob content (such as `data:asBase64`) and metadata (`size`) in-band inside a JMAP response.
- **`Blob/lookup` (Section 4.3)**: Performs reverse lookups mapping `blobId`s to the object IDs referencing them across specified `typeNames` (useful for access-control proxies and reference auditing), returning `unknownDataType` for unsupported or unadvertised types.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the RFC Editor URLs resolve.
