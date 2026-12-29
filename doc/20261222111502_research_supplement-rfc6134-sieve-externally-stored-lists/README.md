# Research Supplement: RFC 6134 -- Sieve Extension: Externally Stored Lists

- **Track / Cells**: Track C (`C712-C714`)
- **Batch**: `21513-b536` (`code-producer-seat`)
- **References**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: A. Melnikov and B. Leiba, "Sieve Extension: Externally Stored Lists", IETF RFC 6134, July 2011 (`https://www.rfc-editor.org/rfc/rfc6134`, `https://datatracker.ietf.org/doc/html/rfc6134`)

## 1. Executive Summary

RFC 6134 defines the `extlists` Sieve capability, allowing email filtering scripts (RFC 5228) to reference externally maintained lists -- such as CardDAV address books, LDAP groups, or site-managed allow/block lists -- without hardcoding individual addresses or strings inside the Sieve script itself. Lists are identified by opaque URIs (for example, `tag:` URIs) and evaluated via the `:list` match type on tests (`header`, `address`, `envelope`, `string`) or the `:list` argument to `redirect`, plus a `valid_ext_list` test for checking list availability.

## 2. Capability, Match Type, and Syntax

Scripts MUST declare `require ["extlists"];` before using any of the extension's features:

1. **`:list` match type**: Used anywhere a standard Sieve match type (`:is`, `:contains`, `:matches`) is accepted. The key-list argument contains one or more list URIs rather than literal comparison strings:
   ```sieve
   require ["extlists", "fileinto"];
   if address :list "from" "tag:example.com,2011-01-01:addrbook:friends" {
       fileinto "Friends";
   }
   ```
2. **`:list` modifier on `redirect`**: Expands an external list of recipient addresses as forwarding targets, subject to site-defined fan-out and loop-prevention limits:
   ```sieve
   require ["extlists"];
   if header :is "subject" "Urgent Alert" {
       redirect :list "tag:example.com,2011-01-01:groups:oncall";
   }
   ```
3. **`valid_ext_list` test**: Takes a string-list of URIs and evaluates to `true` only if every named list exists, is accessible to the script owner, and is valid for the Sieve engine to query.

## 3. URI Semantics, Privacy, and Operational Constraints

- **Opaque URI naming**: RFC 6134 intentionally avoids mandating a single backend protocol (LDAP, CardDAV, SQL, ACAP). Implementations map URIs (often `tag:` URIs per RFC 4151 or `urn:` identifiers) to internal directory lookups.
- **No arbitrary enumeration**: The `:list` match type only answers membership queries (`is value X in list L?`). Scripts cannot iterate over or exfiltrate all members of a private corporate distribution list or external blocklist.
- **Comparators and normalization**: How a list performs matching (case-folding, Unicode normalization, local-part vs. domain matching) is defined by the list's own semantics; explicit `:comparator` arguments MAY be ignored or rejected if incompatible with the backing store.
- **Failure handling**: If an external list is temporarily unreachable during delivery, implementations SHOULD treat the condition as a temporary failure (or fall back according to site policy) rather than silently misrouting mail; `valid_ext_list` allows scripts to guard optional lists.

## 4. Security Considerations

- **Amplification via `redirect :list`**: Expanding a large external group inside a mail delivery filter can amplify spam or cause mail loops. RFC 6134 requires enforcing site limits on total redirected recipients and honoring loop-detection headers (`Received`, `Auto-Submitted`).
- **Access control**: List lookups MUST execute with the privileges of the Sieve script's owner, preventing a user from probing membership in restricted lists via crafted `:list` URIs.
- **Denial of service**: External directory lookups add latency to SMTP/LMTP delivery; implementations should cache list lookups or cap per-message external queries.

## 5. Verification Notes

- Docs-only research supplement (`compiled_by_producer: false`).
- Integrator verification: confirm RFC 6134 URLs resolve and syntax/semantics match the IETF specification.
