# RFC 5231: Sieve Email Filtering -- Relational Extension Research Supplement

- **Batch**: `21513-b493` (`offset-producer-seat`)
- **Track / Cells**: Track C (`C655-C657`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [RFC 5231 -- Sieve Email Filtering: Relational Extension](https://www.rfc-editor.org/info/rfc5231/) (W. Segmuller, B. Leiba, January 2008; Standards Track; obsoletes RFC 3431)

## 1. Overview & Capability String

RFC 5231 defines the `relational` extension for the Sieve mail filtering language (RFC 5228). Scripts declare `require ["relational", "comparator-i;ascii-numeric"];` (or another ordered comparator) to perform relational comparisons (`gt`, `ge`, `lt`, `le`, `eq`, `ne`) on message values and on entity counts in `address`, `envelope`, and `header` tests.

## 2. Match Types & Relational Operators

RFC 5231 adds two match types to Sieve's `MATCH-TYPE` grammar:

- **Operators (`relational-match`)**: `"gt"` (`>`), `"ge"` (`>=`), `"lt"` (`<`), `"le"` (`<=`), `"eq"` (`==`), `"ne"` (`!=`).
- **`:value <relational-match>`**: Compares message-derived string values (left-hand side) against the test's key-list (right-hand side) using any comparator that supplies ordering (sort) information. When multiple values exist on either side, the test evaluates to true if _any_ pair satisfies the relation.
- **`:count <relational-match>`**: Counts the number of matching entities in the message and compares that non-negative integer against the test's key-list. It SHOULD be used with a numeric comparator such as `i;ascii-numeric`.

## 3. Entity Counting Semantics

- **`header :count`**: Counts the number of header fields with the specified names present in the message.
- **`address :count`**: Counts the total number of RFC 2822 `mailbox` elements across all specified address headers (for example, `["to", "cc"]` yields the combined total of `To` and `Cc` mailboxes; RFC 2822 group names are ignored while their contained mailboxes are counted). Separate per-header counts require distinct tests combined with `allof` or `anyof`.
- **`envelope :count`**: Counts the addresses in the specified envelope part (`from` or `to`).

## 4. Comparator Requirements & Security Invariants

1. **Mandatory `i;ascii-numeric` support**: Every implementation of `relational` MUST support the `i;ascii-numeric` comparator (RFC 4790) for at least 32-bit unsigned integers (negative numbers are not supported by `i;ascii-numeric`).
2. **No action side effects**: `relational` only adds match types; it does not alter implicit `keep` or explicit Sieve actions.
3. **Envelope privacy invariant (Section 10)**: An implementation MUST ensure that `envelope "to"` reflects only the delivery to the current user (always count 1 for the script's owner) so a recipient cannot use `:count` or `:value` to detect BCC recipients or other deliveries of the same message.

## 5. References

- Segmuller, W., & Leiba, B. (2008). _Sieve Email Filtering: Relational Extension_ (RFC 5231). IETF. https://www.rfc-editor.org/info/rfc5231/
- DOI: https://doi.org/10.17487/RFC5231
