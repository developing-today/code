# Research Supplement: RFC 7952 -- Defining and Using Metadata with YANG

- **Batch**: `21513-b282` (`Track C`, cells `C373`-`C375`)
- **Primary Source**: IETF RFC 7952, _Defining and Using Metadata with YANG_, August 2016 (`https://www.rfc-editor.org/info/rfc7952/`)
- **Updates**: RFC 6110 (DSDL / RELAX NG validation for YANG)
- **Scope**: Additive, docs-only data-modeling and wire-encoding reference covering the `ietf-yang-metadata` module (`md:annotation`), attachment rules, and RFC 7951-compatible JSON `@` metadata object encoding.

## 1. Defining Metadata Annotations (`md:annotation`)

RFC 7952 standardizes decentralized, collision-free metadata annotations for YANG (RFC 7950) data node instances via the `annotation` YANG extension defined in module `ietf-yang-metadata` (typically imported with prefix `md`). Each annotation is declared at the top level of a YANG module:

```yang
md:annotation last-modified {
  type yang:date-and-time;
  description "Timestamp of the most recent modification.";
}
```

Key design goals include decentralized module-scoped naming, server capability discovery in NETCONF/RESTCONF, and graceful handling so clients that do not recognize an annotation do not break.

## 2. Attachment Scope and Structural Constraints

- **Node-instance granularity**: Annotations attach to individual instances of YANG data nodes (`anydata`, `container`, `leaf`, `leaf-list` entry, or `list` entry).
- **No whole-list or whole-leaf-list attachment**: RFC 7952 forbids attaching an annotation directly to an entire `list` or `leaf-list` collection as a whole; metadata applying to a collection must be attached to an individual entry or inherited from a parent container (as noted in RFC 10099 for `immutable` flags).

## 3. JSON Encoding (Section 5.2)

RFC 7952's JSON encoding preserves RFC 7951 data node encoding unchanged and carries annotations in sibling or nested JSON objects prefixed with `@` (COMMERCIAL AT), using RFC 7951 namespace-qualification (`<module-name>:<annotation-name>`):

```json
{
  "foo:flag": true,
  "@foo:flag": {
    "example-last-modified:last-modified": "2015-09-16T10:27:00Z"
  }
}
```

- For scalar `leaf` nodes, the metadata object sits alongside the leaf member under key `"@<leaf-name>"`.
- For `container` and `list` entry objects, the metadata object is embedded inside the object under key `"@"`.
- Annotation values follow the same RFC 7951 scalar/JSON type rules (e.g., Base64 strings for `binary`, lexical strings for `int64`/`uint64`/`decimal64`).

## 4. Verification Boundary

This supplement is docs-only (`compiled_by_producer: false`). It summarizes RFC 7952 metadata annotation definitions and JSON encoding rules for configuration-protocol design without modifying repository code or claiming compiled verification.

- **Primary Source**: IETF RFC 7952, _Defining and Using Metadata with YANG_, August 2016 (`https://www.rfc-editor.org/info/rfc7952/`)
