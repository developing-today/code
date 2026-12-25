# Research Supplement: RFC 5233 -- Sieve Email Filtering: Subaddress Extension

- **Batch**: `21513-b498` (`code-producer-seat`, Track C `C661-C663`)
- **Primary Source**: K. Murchison, _Sieve Email Filtering: Subaddress Extension_, IETF RFC 5233, Standards Track, January 2008, obsoletes RFC 3598 ([RFC Editor](https://www.rfc-editor.org/info/rfc5233/)).
- **Related Standards**: RFC 5228 (Sieve Base Specification), RFC 2822 (Internet Message Format), RFC 3598 (obsoleted predecessor).

## 1. Purpose and Scope

Many mail delivery systems support **subaddressing** (also called plus-addressing or detail addressing), where an email address's `local-part` is split by a site-defined separator character (commonly `+` or `-`) into a **user** component and a **detail** component, such as `alice+billing@example.com`.

Base Sieve (RFC 5228) provides three address-part tagged arguments for address tests: `:all`, `:localpart`, and `:domain`. RFC 5233 extends Sieve with the `subaddress` capability so scripts can match directly against the `:user` and `:detail` sub-parts of the `local-part` without brittle wildcard or regex parsing.

## 2. Capability Identifier (Section 3)

Scripts using this extension MUST declare the capability string `"subaddress"` in a `require` statement:

```sieve
require ["fileinto", "subaddress"];
```

When `"subaddress"` is required, commands that act exclusively on email addresses (such as `address` and `envelope` from RFC 5228) accept two additional optional `ADDRESS-PART` tagged arguments: `:user` and `:detail`.

## 3. Subaddress Comparisons (Section 4)

### 3.1 Grammar Extension

RFC 5233 extends the `ADDRESS-PART` production from RFC 5228:

```text
ADDRESS-PART =/ ":user" / ":detail"
```

At most one `ADDRESS-PART` argument (`:all`, `:localpart`, `:domain`, `:user`, or `:detail`) may be specified in a single test; specifying multiple address parts is a syntax error.

### 3.2 Extraction Semantics

- **Separator encoding**: The delimiter separating `user` from `detail` is configured by the mail system (not specified inside the Sieve script). The separator itself is excluded from both `:user` and `:detail`.
- **Missing detail**: If an address does not contain a subaddress separator, `:user` evaluates to the full `local-part`, and `:detail` does not match any key (note: an empty detail such as `alice+@example.com` matches the empty string `""`, whereas `alice@example.com` has no detail part at all and fails to match `""`).
- **Missing user**: If the `local-part` begins with the separator (e.g., `+archive@example.com`), `:user` is the empty string `""` and `:detail` is `"archive"`.

### 3.3 Envelope vs. Header Address Matching

RFC 5233 emphasizes combining `subaddress` with the `envelope` test (from RFC 5228) when routing mailing lists, aliases, or virtual domains:

```sieve
require ["envelope", "subaddress", "fileinto"];

if envelope :detail "to" "lists" {
    fileinto "INBOX.lists";
}
```

Because `To:` or `Cc:` headers often contain a list address rather than the recipient's subaddressed delivery address, the SMTP envelope `RCPT TO` (`envelope :detail "to"`) is frequently the only place where the recipient's detail tag is preserved.

## 4. Changes Since RFC 3598 (Appendix B)

RFC 5233 obsoleted RFC 3598 (September 2003) to align with the updated Sieve base specification (RFC 5228). Notable changes include:

- Aligning terminology to refer to the zero-length string `""` as "empty" rather than "null" per RFC 5228.
- Fixing the `envelope` test example to use only the `"to"` address.
- Replacing the `:user` example with one avoiding unexpected matching behavior.
- Restricting example domains to RFC 2606 reserved domains (`example.com`, `example.org`).

## 5. Security and Operational Considerations (Section 6)

RFC 5233 introduces no new security concerns beyond those documented in RFC 5228. Operational teams deploying `subaddress` should keep the following in mind:

- **MTA/MDA separator consistency**: The Sieve interpreter's configured subaddress separator must match the MTA/LMTP delivery agent (e.g., Postfix `recipient_delimiter`, Dovecot `recipient_delimiter`, Cyrus `altnamespace`/delimiter) so routing rules and mailbox delivery agree.
- **Case folding**: Comparator rules (`i;ascii-casemap` by default in Sieve) govern `:user` and `:detail` matching unless overridden with `:comparator`.
- **Folder auto-creation**: Scripts that combine `subaddress` with `variables` (RFC 5229) and `fileinto :create` (RFC 5490) should validate or sanitize `:detail` values to prevent unbounded mailbox creation from untrusted external senders.

## 6. References

1. K. Murchison, _RFC 5233: Sieve Email Filtering: Subaddress Extension_, January 2008: https://www.rfc-editor.org/info/rfc5233/
2. P. Guenther, T. Showalter (Eds.), _RFC 5228: Sieve: An Email Filtering Language_, January 2008: https://www.rfc-editor.org/info/rfc5228/
3. K. Murchison, _RFC 3598: Sieve Email Filtering -- Subaddress Extension_ (Obsoleted), September 2003: https://www.rfc-editor.org/info/rfc3598/
