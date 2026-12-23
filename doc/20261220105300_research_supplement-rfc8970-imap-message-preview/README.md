# Research Supplement: RFC 8970 -- IMAP4 Extension: Message Preview Generation

- **Batch / Track / Cells**: `21513-b439` / Track C / `C583-C585`
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - M. Slusarz, "IMAP4 Extension: Message Preview Generation", RFC 8970, IETF Proposed Standard (EXTRA Working Group), December 2020 (`https://www.rfc-editor.org/info/rfc8970/`, DOI `https://doi.org/10.17487/RFC8970`)

## 1. Motivation: Avoiding Unpipelineable Client-Side Preview Fetches

Modern email clients display short contextual text snippets for each message in a mailbox list. Generating those snippets client-side over standard IMAP (RFC 3501) is expensive and cannot be pipelined:

1. The client must first issue `FETCH BODYSTRUCTURE` and wait for the response to determine which MIME body part(s) contain human-readable text.
2. Only after parsing `BODYSTRUCTURE` can the client issue one or more `FETCH BODY[...]` requests.
3. For `text/html` parts, stripping markup tags may leave far fewer visible characters than the raw byte slice requested, forcing clients either to over-fetch entire parts or to issue additional partial `FETCH` round trips.

RFC 8970 moves preview extraction to the server so clients receive consistent, abbreviated plain-text previews in a single round trip.

## 2. Capability and `FETCH PREVIEW` Semantics

- **Capability Name**: Servers advertise support via the `PREVIEW` capability token.
- **FETCH Data Item**: Clients request previews by including the `PREVIEW` attribute in a `FETCH` command (supporting lazy generation via `PREVIEW (LAZY)` so servers can return `NIL` rather than blocking on expensive on-demand body parsing when a preview is not yet cached).
- **Pre-Generation and Caching**: Because reading full message bodies at list time can be storage-intensive, servers may pre-generate and cache previews at delivery time.

## 3. Security and Confidentiality Requirements

Preview snippets are derived directly from message bodies and can expose sensitive content. RFC 8970 requires that any server-side cached or stored preview data **MUST** be protected with authorization and confidentiality controls equivalent to those protecting the underlying source message.

## 4. Verification & Handoff Notes

- Docs-only additive supplement; `compiled_by_producer: false`.
- Integrator verification: check ASCII cleanliness, confirm primary source URL resolves, and run repository markdown/doc checks if configured.
