# IETF RFC 5703 -- Sieve Email Filtering: MIME Part Tests, Iteration, Extraction, Replacement, and Enclosure

- **Batch**: `21513-b534` (`code-producer-seat`, Track C, cells `C709-C711`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: T. Hansen and C. Daboo, "Sieve Email Filtering: MIME Part Tests, Iteration, Extraction, Replacement, and Enclosure", IETF RFC 5703, October 2009 (`https://datatracker.ietf.org/doc/html/rfc5703`)

## 1. Overview and Capability Identifiers

Base Sieve (RFC 5228) inspects only top-level RFC 5322 message headers. **RFC 5703** extends Sieve to traverse, test, extract from, and rewrite nested **MIME** body-part trees (`multipart/*`, `message/rfc822`, attachments). It defines five independently `require`-able capability strings so mail servers can expose read-only inspection without necessarily permitting message mutation:

| Capability String | Functionality                                                                                                                                                       |
| ----------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `"mime"`          | Extends `header`, `address`, and `exists` tests with `:mime` and MIME-parameter modifiers (`:anychild`, `:type`, `:subtype`, `:contenttype`, `:param`).             |
| `"foreverypart"`  | Adds the `foreverypart` depth-first MIME tree loop and `break` control statement (with optional `:name` loop labels).                                               |
| `"extracttext"`   | Adds the `extracttext` action (requires `"variables"` + `"foreverypart"`) to capture decoded text from the current MIME part into a Sieve variable.                 |
| `"replace"`       | Adds the `replace` action to substitute the current MIME part (or entire message) with a replacement text/MIME part (for example, stripping dangerous attachments). |
| `"enclose"`       | Adds the `enclose` action to wrap the original message as a `message/rfc822` attachment inside a new `multipart/mixed` wrapper with a warning notice.               |

## 2. MIME Header Test Modifiers (`"mime"`)

When `"mime"` is required, `header :mime` inspects structured MIME headers (`Content-Type`, `Content-Disposition`) on the current MIME context (or across all descendants when `:anychild` is specified):

- `:type` / `:subtype` / `:contenttype`: Match the primary type (`application`), subtype (`pdf`), or combined `type/subtype` (`application/pdf`) of `Content-Type`, ignoring trailing parameters and case.
- `:param ["filename", "name"]`: Extracts and tests specific RFC 2045/2231 MIME header parameter values (automatically handling RFC 2231 continuations and character-set decoding).

### Example: Stripping Executable Attachments Inside `foreverypart`

```sieve
require ["foreverypart", "mime", "replace"];

foreverypart :name "scan" {
    if header :mime :param "filename" :matches "Content-Disposition" "*.exe" {
        replace :subject "Attachment stripped"
            "An executable attachment was removed by mail policy.";
    }
}
```

## 3. Traversal, Extraction, and Security Boundaries

1. **Depth-First Traversal Order**: `foreverypart` visits the root message and then recurses depth-first through child MIME parts. `break :name "..."` exits a named enclosing loop cleanly.
2. **Bounded Extraction (`extracttext :first <N>`)**: `extracttext` supports `:first <octets>` to cap how many decoded bytes are copied into a Sieve variable, preventing memory exhaustion on multi-megabyte parts.
3. **DKIM & Signature Impact**: `replace` and `enclose` mutate the delivered MIME structure, which invalidates original DKIM body hashes (`bh=`) if executed before DKIM verification; servers must run authentication checks prior to Sieve mutation.

## 4. Verification Notes

- Docs-only additive supplement (`compiled_by_producer: false`).
- Integrator verification: check Markdown formatting, verify RFC 5703 URL (`https://datatracker.ietf.org/doc/html/rfc5703`), and confirm the five capability names (`mime`, `foreverypart`, `extracttext`, `replace`, `enclose`).
