# RFC 9989: Domain-Based Message Authentication, Reporting, and Conformance (DMARC)

- **Status:** Proposed Standard (IETF Standards Track)
- **Working Group / Area:** DMARC / ART
- **Published:** May 2026
- **Editors:** T. Herr (Valimail), J. Levine (Standcore)
- **Obsoletes:** RFC 7489, RFC 9091
- **Companion Documents:** RFC 9990 (Aggregate Reporting), RFC 9991 (Failure Reporting)
- **DOI:** 10.17487/RFC9989
- **Canonical Source:** https://www.rfc-editor.org/info/rfc9989/

## 1. Overview and Key Changes from RFC 7489

RFC 9989 elevates DMARC to an IETF Standards Track protocol and replaces both RFC 7489 (Informational) and RFC 9091 (Experimental PSD extension). Key architectural changes:

1. **DNS Tree Walk replaces the Public Suffix List (PSL):** Organizational Domain and policy discovery use a bounded DNS Tree Walk (maximum 8 DNS queries) with the `psd` tag (`y`/`n`/`u`), removing reliance on an out-of-band PSL and the experimental PSD registry.
2. **Tag Updates:** Adds `np` (non-existent subdomain policy), `psd` (Public Suffix Domain indicator), and `t` (`y`/`n` test mode replacing `pct`). Marks `pct`, `rf`, and `ri` as `historic`, and removes `!size` reporting URI size limits (`obs-dmarc-report-size` must be ignored).
3. **Modularized Reporting:** Splits aggregate reporting into RFC 9990 and failure reporting into RFC 9991.
4. **Interoperability Safeguards (Section 7.4):** General-purpose user mail domains SHOULD NOT publish `p=reject`, domains publishing `p=reject` MUST NOT rely solely on SPF (MUST DKIM-sign), and Mail Receivers MUST NOT reject messages solely on `p=reject` without additional analysis (otherwise MUST treat as `p=quarantine`).

## 2. DMARC Policy Record Format (Sections 4.7-4.8)

Published as a DNS TXT record at `_dmarc.<domain>` (multiple character-strings MUST be concatenated in order). Unknown tags MUST be ignored.

| Tag     | Required / Default                                           | Valid Values                                           | Semantics                                                                                                                                          |
| ------- | ------------------------------------------------------------ | ------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| `v`     | REQUIRED (must be first)                                     | `DMARC1` (case-sensitive)                              | Protocol version; if absent, not first, or != `DMARC1`, ignore entire record                                                                       |
| `p`     | RECOMMENDED (defaults to `none` if omitted with valid `rua`) | `none` / `quarantine` / `reject`                       | Domain Owner Assessment Policy for queried domain and fallback for subdomains                                                                      |
| `sp`    | OPTIONAL                                                     | `none` / `quarantine` / `reject`                       | Assessment policy for existing subdomains of an Organizational Domain / PSD                                                                        |
| `np`    | OPTIONAL                                                     | `none` / `quarantine` / `reject`                       | Assessment policy for non-existent subdomains (NXDOMAIN per RFC 8020); falls back to `sp`, then `p`                                                |
| `adkim` | OPTIONAL (default `r`)                                       | `r` (relaxed) / `s` (strict)                           | DKIM Identifier Alignment mode                                                                                                                     |
| `aspf`  | OPTIONAL (default `r`)                                       | `r` (relaxed) / `s` (strict)                           | SPF Identifier Alignment mode                                                                                                                      |
| `psd`   | OPTIONAL (default `u`)                                       | `y` / `n` / `u`                                        | `y`: PSD (MUST be set by PSOs); `n`: Organizational Domain (not PSD); `u`: unknown                                                                 |
| `t`     | OPTIONAL (default `n`)                                       | `y` / `n`                                              | Test mode (`y` lowers effective enforcement by one level: `reject -> quarantine`, `quarantine -> none`, and signals special intermediary handling) |
| `rua`   | OPTIONAL                                                     | Comma-separated RFC 3986 URIs                          | Aggregate report destinations (Mail Receivers MUST support `mailto:`)                                                                              |
| `ruf`   | OPTIONAL                                                     | Comma-separated RFC 3986 URIs                          | Failure report destinations (MUST NOT be published by multi-org PSDs)                                                                              |
| `fo`    | OPTIONAL (default `0`)                                       | Colon-separated `0`/`1` (mutually exclusive), `d`, `s` | Failure reporting options (ignored if `ruf` absent)                                                                                                |

## 3. DNS Tree Walk Algorithm (Section 4.10)

### 3.1 Bounded Query Walk (Max 8 Queries)

1. Query `_dmarc.<start_domain>` for TXT records; keep only records starting with `v=DMARC1`. If multiple valid DMARC records exist at a single node, discard all of them.
2. If a single valid record remains and contains `psd=n` or `psd=y`, stop.
3. Split the subject domain into `x` labels (numbered right-to-left).
   - If `x < 8`: remove the left-most label for the next query.
   - If `x >= 8`: truncate left-most labels so **7 labels remain** (preventing DNS DoS on deeply nested labels; total queries never exceed 8).
4. Repeat removing the left-most label until a `psd=n` / `psd=y` stop condition triggers or no labels remain.

### 3.2 Policy Discovery Precedence (Section 4.10.1)

1. Author Domain (`p` tag applies).
2. Organizational Domain of Author Domain (`sp` for existing subdomain, `np` for non-existent subdomain, else `p`).
3. PSD of Author Domain (only when neither Author Domain nor Organizational Domain publishes a record).

- If a discovered record lacks a valid `p` (or has an invalid `sp`/`np`), treat as `p=none` if a syntactically valid `rua` URI is present; otherwise apply no DMARC processing.

### 3.3 Organizational Domain Selection for Relaxed Alignment (Section 4.10.2)

Inspect valid DMARC records found by the Tree Walk from longest to shortest domain:

1. First record with `psd=n` -> that domain is the Organizational Domain.
2. First record (other than the starting domain) with `psd=y` -> the domain **one label below** it is the Organizational Domain.
3. Otherwise -> the valid record with the **fewest labels** is the Organizational Domain.
4. If none found -> the initial target domain is the Organizational Domain.

## 4. Mail Receiver Evaluation Flow (Sections 4.4 & 5.3)

1. Extract the single Author Domain from `RFC5322.From` (converting U-labels to A-labels per RFC 5890). Messages with zero or multiple domains are outside core scope (Section 11.5 recommends evaluating each up to a DoS cap and applying the strictest failing policy, or negative disposition upfront).
2. Run Policy Discovery (Section 4.10.1); if no policy record applies, terminate (`none`).
3. Evaluate underlying mechanisms: DKIM (`d=` domain on validated signatures, RFC 6376) and SPF (`RFC5321.MailFrom` identity only, RFC 7208; never HELO except null reverse-path).
4. Check Identifier Alignment (case-insensitive per RFC 4343): strict requires exact domain match; relaxed requires identical Organizational Domain.
5. Verdict is `pass` if at least one Authenticated Identifier aligns; otherwise `fail` (or `temperror`/`permerror` on DNS/syntax failure).
6. Apply local disposition policy (SHOULD record `Authentication-Results` per RFC 8601; `p=none` MUST NOT alter mail handling) and store results for daily aggregate reporting (RFC 9990).

## 5. IANA Considerations (Section 9)

- Updates `Email Authentication Methods` (`dmarc` with `header.from` and `policy.dmarc`, Specification Required).
- Updates `Email Authentication Result Names` (`fail`, `none`, `pass`, `permerror`, `temperror`, Specification Required).
- Updates `DMARC Tags` registry (adds `t`, marks `pct`, `rf`, `ri` as `historic`, updates active tags to RFC 9989).
- Updates `DMARC Report Formats` (`afrf`) and `Underscored and Globally Scoped DNS Node Names` (`TXT _dmarc`).

## 6. Security and Privacy Considerations (Sections 10-11)

- **Permissive SPF Sources:** Use `?` qualifier in SPF for third-party sources that should not produce an SPF `pass` for DMARC.
- **DNS Security:** Recommend DNSSEC (RFC 9364), DoT (RFC 7858), and DoH (RFC 8484) to mitigate spoofing and snooping.
- **Relaxed Alignment Exposure:** Compromised subdomains can pass relaxed alignment; strict alignment (`adkim=s; aspf=s`) and explicit `psd=n` on Organizational Domains mitigate parent/sibling mis-scoping.
- **Display Name Attacks:** Out of scope for DMARC; must be addressed by MUA/filtering layers.
- **External Reporting & Privacy:** External `rua`/`ruf` destinations require DNS verification (RFC 9990 Section 4); multi-org PSDs MUST NOT publish `ruf`.

## 7. Implementation Checklist

- [ ] Implement the 8-query-bounded DNS Tree Walk (`psd=y`/`psd=n`/`psd=u`) for both policy discovery and Organizational Domain determination.
- [ ] Enforce strict ABNF parsing (`v=DMARC1` first, case-sensitive; ignore unknown tags and obsolete `!size` suffixes; discard multiple TXT records at one node).
- [ ] Support `np` (NXDOMAIN subdomain policy) and `t=y` (test mode one-level-down handling).
- [ ] Enforce Mail Receiver interoperability rule: never reject solely on `p=reject` without corroborating local analysis.
- [ ] Preserve per-message SPF (`mfrom` domain + result) and DKIM (`d=`, `s=` + result) outcomes for RFC 9990 aggregate reporting.
