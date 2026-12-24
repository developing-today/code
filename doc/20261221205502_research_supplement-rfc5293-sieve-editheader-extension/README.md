# Research Supplement: RFC 5293 -- Sieve Email Filtering: Editheader Extension

- **Batch / Cell**: `21513-b507` / Track C (`C673-C675`)
- **Primary Reference**: RFC 5293 -- Sieve Email Filtering: Editheader Extension, J. Degener, P. Guenther, August 2008 (`https://datatracker.ietf.org/doc/html/rfc5293`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Capability and Actions

RFC 5293 defines the `editheader` Sieve capability, adding two actions that mutate the RFC 5322 message header block during script execution:

1. **`addheader [:last] <field-name: string> <value: string>`**
   - Inserts a new header field at the **beginning** of the message header by default, or at the **end** of the header block when `:last` is specified.
   - Does not replace existing headers with the same name; multiple occurrences are permitted.
2. **`deleteheader [:index <fieldno: number> [:last]] [COMPARATOR] [MATCH-TYPE] <field-name: string> [<value-patterns: string-list>]`**
   - Removes all matching occurrences of `<field-name>` (case-insensitive field name).
   - If `<value-patterns>` is omitted, deletes all occurrences of `<field-name>` (subject to `:index`).
   - `:index <n>` restricts deletion to the `n`-th occurrence (1-based from the top, or from the bottom when combined with `:last`).

## 2. Script Evaluation Semantics (Section 5)

- **Immediate visibility**: Header modifications take effect **immediately** for all subsequent tests (`header`, `address`, `exists`) and actions (`fileinto`, `keep`, `redirect`) in the same Sieve script.
- **No implicit-keep cancellation**: Executing `addheader` or `deleteheader` does **not** cancel the implicit `keep` action; the modified message is still delivered to `INBOX` unless another action (such as `discard` or `fileinto`) overrides it.
- **Interaction with `reject`**: Per RFC 5293, `editheader` changes apply to the message copy being filtered; implementations SHOULD avoid mutating headers in ways that break DSN / MDN loop detection.

## 3. Security and Integrity Constraints (Sections 4--6)

- **Protected headers (`Received`)**: Implementations MUST NOT allow `deleteheader` to remove `Received` header fields (to preserve mail-loop detection and audit trails), and SHOULD allow site policy to protect additional security headers (e.g., `Authentication-Results`, `DKIM-Signature`, `Auto-Submitted`).
- **Syntax validation**: `addheader` MUST reject syntactically invalid RFC 5322 field names (e.g., containing `:`, whitespace, or control characters) and MUST fold or reject raw CR/LF injections in `<value>` to prevent header smuggling.
- **DKIM impact**: Modifying or deleting signed headers invalidates upstream DKIM signatures on redirected messages; scripts should prefer adding private `X-*` tags rather than mutating `Subject` or `From` before `redirect`.
