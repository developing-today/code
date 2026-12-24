# RFC 5232: Sieve Email Filtering -- Imap4flags Extension Research Supplement

- **Batch**: `21513-b496` (`code-producer-seat`)
- **Track / Cells**: Track C (`C658-C660`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: [RFC 5232 -- Sieve Email Filtering: Imap4flags Extension](https://www.rfc-editor.org/info/rfc5232/) (A. Melnikov, January 2008; Standards Track; SIEVE Working Group)

## 1. Overview & Capability String

RFC 5232 defines the `imap4flags` extension for the Sieve mail filtering language (RFC 5228), enabling delivery-time scripts to assign both IMAP system flags (such as `\Seen`, `\Flagged`, `\Deleted`) and custom IMAP keywords to messages delivered via `keep` or `fileinto`.

Conformant implementations MUST support:

- Actions: `setflag`, `addflag`, `removeflag`
- Test: `hasflag`
- Tagged argument: `:flags` on `keep` and `fileinto`

## 2. Internal Flag State & Variables Integration

- **Internal flag variable**: Without `variables` (RFC 5229), `imap4flags` maintains a single implicit internal variable holding the current set of space-delimited IMAP flags. Its value is applied to `keep` (including implicit `keep`) and `fileinto` whenever `:flags` is not explicitly specified.
- **Explicit named flag variables**: When `require "variables"` is also active, `setflag`, `addflag`, `removeflag`, and `hasflag` accept an optional `<variablename: string>` parameter so scripts can manage multiple independent flag sets. Using an explicit variable name without requiring `variables` MUST trigger an error.
- **Action semantics**:
  - `setflag`: Replaces the target flag set with the given list.
  - `addflag`: Adds flags without removing existing ones.
  - `removeflag`: Clears specified flags; removing an unset flag is a no-op (not an error).
- **Duplicate delivery rule**: When `keep`/`fileinto` executes multiple times and duplicate elimination occurs, the last flag list value MUST win.

## 3. Validity, Non-Settable Flags & Fault Tolerance

1. **Invalid and non-settable flags**: Flag names must conform to IMAP ABNF (strict ASCII). Special non-settable system flags such as `\Recent` MUST be ignored if included in a flag list.
2. **Non-fatal permanent storage limits**: The Sieve interpreter MUST ignore any flag that the target mailbox cannot store permanently; failure to store a flag MUST NOT abort script execution.
3. **Scoped security invariant (Section 7)**: `imap4flags` acts strictly on the message currently being delivered and intentionally cannot modify flags on arbitrary existing messages in the IMAP mailstore.

## 4. References

- Melnikov, A. (2008). _Sieve Email Filtering: Imap4flags Extension_ (RFC 5232). IETF. https://www.rfc-editor.org/info/rfc5232/
- DOI: https://doi.org/10.17487/RFC5232
