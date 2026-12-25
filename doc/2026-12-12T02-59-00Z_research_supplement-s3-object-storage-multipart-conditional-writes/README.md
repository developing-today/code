# Track B Supplement (B55-B57): S3-Compatible Object Storage, Multipart Uploads & Conditional Writes

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track B (Storage, Blobs & Content Addressing) -- `B55`, `B56`, `B57`
- **Created**: 2026-12-12T02:59:00Z

## 1. Scope & Motivation

When backing up content-addressed ID blobs, snapshot packfiles, or shared coordination
manifests to S3-compatible object stores (Amazon S3, Cloudflare R2, MinIO), naive
`PutObject` overwrites can silently clobber concurrent writers. Conditional write
headers (`If-None-Match` and `If-Match`) turn object storage into a strongly
consistent compare-and-swap (CAS) primitive without requiring an external lock
service.

## 2. Conditional Write Semantics (`B55`)

| Header               | Condition Checked                         | Success Case                                 | Failure / Conflict Response                                                                            |
| -------------------- | ----------------------------------------- | -------------------------------------------- | ------------------------------------------------------------------------------------------------------ |
| `If-None-Match: *`   | Key does not yet exist                    | Creates immutable blob/manifest atomically   | `412 Precondition Failed` (already exists) or `409 ConditionalRequestConflict` (concurrent write race) |
| `If-Match: "<etag>"` | Current object ETag matches supplied ETag | Atomically advances mutable pointer/manifest | `412 Precondition Failed` (stale ETag) or `409 ConditionalRequestConflict` (concurrent race)           |

Primary references:

- Amazon S3 `CompleteMultipartUpload` API (`If-Match`, `If-None-Match`, `412`/`409`): https://docs.aws.amazon.com/AmazonS3/latest/API/API_CompleteMultipartUpload.html
- Enforce conditional writes on Amazon S3 buckets (bucket policies): https://docs.aws.amazon.com/AmazonS3/latest/userguide/conditional-writes-enforce.html

## 3. Multipart Upload Interactions & Policy Gotchas (`B56`)

Large blob backups and packfiles use multipart uploads (`CreateMultipartUpload` ->
`UploadPart` -> `CompleteMultipartUpload`):

- **Where Conditional Headers Apply**: `CreateMultipartUpload`, `UploadPart`, and
  `UploadPartCopy` do **not** accept conditional write headers; the precondition is
  evaluated atomically on `CompleteMultipartUpload`.
- **Handling `409 ConditionalRequestConflict`**: If two writers race to complete a
  multipart upload against the same key, the loser receives `409`. On `409`, fetch
  the object's latest ETag, re-initiate `CreateMultipartUpload`, and re-upload parts
  rather than retrying the stale `CompleteMultipartUpload` token.
- **Bucket-Policy Enforcement Caveat**: When enforcing `s3:if-match` or
  `s3:if-none-match` via bucket policy, you must exempt `CreateMultipartUpload`,
  `UploadPart`, and `UploadPartCopy` using `s3:ObjectCreationOperation`; note also
  that enforcing conditional writes via bucket policy blocks `CopyObject` into that
  prefix.

## 4. Recommendations for ID Remote Storage (`B57`)

1. **Content-Addressed Blobs**: Always upload immutable BLAKE3-keyed blobs with
   `If-None-Match: *` and treat `412 Precondition Failed` as an idempotent success
   (content already stored).
2. **Mutable Manifests / Pointers**: Update head pointers using `If-Match: <etag>`
   optimistic concurrency with bounded jittered retry on `412`/`409`.
3. **Abort Stale Multipart Uploads**: Configure bucket lifecycle rules to abort
   incomplete multipart uploads (e.g., after 24 hours) so interrupted client backups
   do not leak orphaned part storage.
   | Header | Condition Checked | Success Case | Failure / Conflict Response |
   | --- | --- | --- | --- |
   | `If-None-Match: *` | Key does not yet exist | Creates immutable blob/manifest atomically | `412 Precondition Failed` (already exists) or `409 ConditionalRequestConflict` (concurrent write race) |
   | `If-Match: "<etag>"` | Current object ETag matches supplied ETag | Atomically advances mutable pointer/manifest | `412 Precondition Failed` (stale ETag) or `409 ConditionalRequestConflict` (concurrent race) |
