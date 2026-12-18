# Research Supplement: RFC 8089 -- The `file` URI Scheme

- **Track / Cells**: Track C (`C430`-`C432`)
- **Batch**: `21513-b325`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [RFC 8089 -- The "file" URI Scheme (M. Kerwin, February 2017)](https://www.rfc-editor.org/info/rfc8089/)

## 1. Purpose and Standards Standing

RFC 8089 defines the permanent `file` URI scheme (updating RFC 1738 and later updated by RFC 9844), building on the generic URI syntax of RFC 3986 (STD 66). A `file` URI identifies an object stored in a structured file system on a host.

## 2. OS-Specific Path Encoding and Normalization (Appendix D)

Translating between native file-system paths and `file` URIs requires careful handling of platform conventions:

- **macOS (HFS+) Normalization (Appendix D.3)**: Hierarchical File System Plus (HFS+) uses a nonstandard Unicode decomposition form similar to Normalization Form D (UAX #15). Parsers and serializers must account for normalization differences when converting between HFS+ file paths and percent-encoded URI segments.
- **Win32 Namespaced Paths**: Windows paths prefixed by `\\?\` (Win32 File Namespaces), `\\.\` (Win32 Device Namespaces), and `\\?\UNC\` ("Long UNC") are explicitly **outside** the normative translation mechanism defined by RFC 8089.

## 3. Nonstandard Variations and UNC Mapping (Appendix E)

RFC 8089 Appendix E catalogs widely encountered legacy variations that are not part of the normative Section 2 grammar, including user information (`E.1`), DOS/Windows drive letters and the vertical-bar `|` convention (`E.2`), backslash separators (`E.4`), and UNC strings (`E.3`).

For translating a UNC filespace selector string into a `file` URI with authority (`Appendix E.3.1`):

1. Start with the `file:` scheme identifier.
2. Append the `//` authority sigil followed by the UNC `host-name`.
3. Transform the `share-name` into an RFC 3986 path segment and append `/` + segment.
4. For each `object-name`, transform it to an RFC 3986 path segment (allowing `:` as a delimiter before stream-name and stream-type if present) and append `/` + segment.

## 4. Engineering Takeaways for URI Parsers

1. **Strict vs. Interop Modes**: Separate normative RFC 8089 parsing from Appendix E compatibility rules (drive letters, backslashes, UNC authority mapping) so security-sensitive path validators do not silently accept ambiguous forms.
2. **Reject Unsupported Win32 Device Prefixes**: Do not attempt ad-hoc translation of `\\.\` or `\\?\` device namespaces into `file:` URIs unless explicitly handled by a platform-aware adapter.
3. **Preserve Percent-Encoding Semantics**: Encode non-unreserved path characters per RFC 3986 Section 2 rather than passing raw OS bytes into URI strings.
