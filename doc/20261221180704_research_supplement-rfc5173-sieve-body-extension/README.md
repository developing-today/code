# Research Supplement: RFC 5173 -- Sieve Email Filtering: Body Extension

- **Batch**: `21513-b502` (`code-producer-seat`, Track C `C667-C669`)
- **Primary Source**: J. Degener, P. Guenther, _Sieve Email Filtering: Body Extension_, IETF RFC 5173, Standards Track, April 2008, updates RFC 5229 ([RFC Editor](https://www.rfc-editor.org/info/rfc5173/)).
- **Related Standards**: RFC 5228 (Sieve Base Specification), RFC 5229 (Sieve Variables Extension), RFC 3629 (UTF-8).

## 1. Capability Identifier and Purpose (Section 3-4)

Base Sieve (RFC 5228) only inspects message envelopes and headers (`header`, `address`, `envelope`). RFC 5173 defines the `"body"` capability, adding the `body` test so scripts can match substrings or patterns inside the MIME body parts of an email message:

```sieve
require ["body", "fileinto"];
```

Optional `COMPARATOR` and `MATCH-TYPE` arguments (e.g., `:contains`, `:is`, `:matches`, `:comparator`) follow standard RFC 5228 ordering rules and default to `:is` with `i;ascii-casemap`.

## 2. Body Transforms (Section 5)

Before running comparisons, the `body` test applies one of three `BODY-TRANSFORM` modes (`:text` is the default when omitted):

1. **`:raw`** (Section 5.1): Treats the entire undecoded message body as a single raw octet string, ignoring MIME boundaries, `Content-Transfer-Encoding` (Base64/quoted-printable), and character sets.
2. **`:content <content-types: string-list>`** (Section 5.2): Inspects MIME parts matching the specified `type` or `type/subtype` (e.g., `body :content "text" :contains "Hello"` or `body :content "message/rfc822" :contains "Hello"`). Implementations decode `Content-Transfer-Encoding` and convert text parts to UTF-8 before passing octets to the comparator.
3. **`:text`** (Section 5.3): Extracts and normalizes human-readable textual content (decoding MIME text parts and optionally stripping markup/formatting from types such as `text/html` where supported) for plain-text matching.

Example:

```sieve
require ["body", "fileinto"];

if body :text :contains ["invoice", "receipt"] {
    fileinto "INBOX.Billing";
}
```

## 3. Interaction with RFC 5229 Variables (Section 6)

RFC 5173 explicitly updates RFC 5229 (_Sieve Variables Extension_) with an important safety and performance constraint:

- **`body` MUST NOT set match variables (`${1}`, `${2}`, ...)**: Even when `:matches` is used with `body`, wildcard captures from message bodies are prohibited from populating match variables (preventing arbitrary multi-megabyte body substrings from being copied into script variables).
- **Key expansion still works**: Variable references inside the `body` test's key-list or `:content` type-list strings ARE still expanded normally when `"variables"` is required.

## 4. Security and Operational Notes (Section 8)

- RFC 5173 explicitly warns that `body` text matching is **not** a replacement for dedicated spam, virus, or security filtering systems (attackers can trivially obfuscate MIME encodings, homoglyphs, or HTML comments).
- Because scanning large attachments or deep MIME trees is far more expensive than header matching, mail servers typically enforce body-scan size limits and encourage pairing `body` tests with short-circuiting header/size guards (`if allof (size :under 100K, body :text :contains ...)`).

## 5. References

1. J. Degener, P. Guenther, _RFC 5173: Sieve Email Filtering: Body Extension_, April 2008: https://www.rfc-editor.org/info/rfc5173/
2. K. Homme, _RFC 5229: Sieve Email Filtering: Variables Extension_, January 2008: https://www.rfc-editor.org/info/rfc5229/
