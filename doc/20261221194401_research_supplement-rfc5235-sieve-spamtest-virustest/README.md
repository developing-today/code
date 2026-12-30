# Research Supplement: RFC 5235 -- Sieve Spamtest and Virustest Extensions

- **Batch / Cell**: `21513-b505` / Track C (`C670-C672`)
- **Primary Reference**: RFC 5235 -- Sieve Email Filtering: Spamtest and Virustest Extensions, C. Daboo, January 2008 (`https://datatracker.ietf.org/doc/html/rfc5235`, obsoletes RFC 3685)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Capability Identifiers

RFC 5235 decouples user Sieve filtering scripts from site-specific anti-spam and anti-virus header formats (such as `X-Spam-Score` or `X-Virus-Scanned`). Instead of matching fragile vendor headers, scripts query standardized normalized evaluation results via three capability strings:

- `"spamtest"` (original 0--10 scale from RFC 3685).
- `"spamtestplus"` (adds the `:percent` tagged argument for finer-grained 0--100 percentage scoring).
- `"virustest"` (0--5 discrete virus-scan outcome scale).

## 2. `spamtest` and `:percent` Scoring Semantics (Section 3)

- **Legacy scale (`spamtest` without `:percent`)**: Returns a string starting with an integer `"0"` through `"10"`, optionally followed by a space and descriptive text:
  - `"0"`: Message was not tested for spam, or the test result could not be determined.
  - `"1"`: Tested and determined to be clear of spam.
  - `"2"`..`"9"`: Increasing likelihood of spam.
  - `"10"`: Almost certainly spam.
- **Percentage scale (`spamtestplus` with `:percent`)**: Returns `"0"` through `"100"`, where `"0"` means not tested / indeterminate, `"1"` means clear, and `"100"` means highest spam probability.
- **Numeric comparisons**: Because the returned string begins with an ASCII decimal number (potentially followed by text), scripts should pair `spamtest` with `comparator-i;ascii-numeric` and `relational` (`:value "ge"`) so `"10"` compares greater than `"2"` and trailing descriptive text is ignored by the numeric comparator.

## 3. `virustest` Classification Scale (Section 4)

The `virustest` test evaluates the anti-virus verdict on a fixed `"0"` through `"5"` scale:

- `"0"`: Message was not tested for viruses, or result is indeterminate.
- `"1"`: Tested and no known viruses found.
- `"2"`: Virus found and replaced with harmless content (e.g., stripped attachment).
- `"3"`: Virus found and successfully cured/cleaned.
- `"4"`: Virus found, not cured, and message is flagged as potentially harmful.
- `"5"`: Virus found and definitively confirmed as malicious.

## 4. Security and Implementation Guidance (Section 6)

- **Header spoofing defense**: Implementations that derive `spamtest`/`virustest` scores from internal MTA headers MUST strip or ignore any pre-existing untrusted headers injected by external senders prior to the local scanner boundary.
- **Portability**: Migrating an organization from SpamAssassin to Rspamd requires updating only the MTA-to-Sieve mapping layer; user Sieve scripts written against `spamtest :percent` continue working unchanged.
