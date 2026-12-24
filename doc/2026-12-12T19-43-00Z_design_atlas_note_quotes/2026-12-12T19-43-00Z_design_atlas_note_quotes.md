# Reopen an exact passage in Atlas Notes

[Issue #22586](https://github.com/developing-today/code/issues/22586) asks for a citation a second reader can open with their own current permission. The source can change even if a quotation remains in the new text. The service must never attach a passage to that replacement silently.

## Decision

- Mint from the existing receipt-checked open operation. Bind the exact source and revision, publication ID and SHA-256 of the original UTF-8 text. The digest catches redaction and reuse of local demo IDs across notebooks with different contents. It can be used to test guesses about a short note. Treat the record as sensitive. It carries neither signature nor proof of authorship.
- Keep only the chosen excerpt and optional immediately adjacent context in the selector. Normalize each field and the document to NFC. Preserve case, spacing and punctuation. Report half-open offsets in Unicode code points in the normalized text. Count overlapping occurrences and require a unique contextual match.
- Resolve against the current reader's visible, current documents. Recheck scope before returning. Treat revoked, hidden, retired, duplicate source identity and changed text alike as unavailable. Only a reader with current access can learn whether a selection is ambiguous or missing. A copy already contains plaintext, which revocation cannot erase.
- The text and browser hosts share a service and transfer one JSON object. No index, rank, clock or shelf is needed to resolve it.

## Related work

The [Web Annotation text quote selector](https://www.w3.org/TR/annotation-model/#text-quote-selector) supplies the exact, prefix and suffix fields. Here multiple matches require more context. [RFC 5829](https://www.rfc-editor.org/rfc/rfc5829) provides version navigation relations. They belong in a separate history browser. [Memento](https://www.rfc-editor.org/rfc/rfc7089) distinguishes an original resource and its historical representations. If time navigation is added, it must yield a concrete revision before citation creation.

## Verified when

The host suite copies a contextual Unicode quote in both directions, opens it after a separate reader gets permission, rejects it after revocation and refuses to follow a correction. Compare the selector with an exhaustive short-string oracle for overlapping matches. Check changed content, identity mismatches and excluded fields separately.
