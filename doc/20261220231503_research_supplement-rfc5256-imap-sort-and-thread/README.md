# Research Supplement: RFC 5256 -- IMAP SORT and THREAD Extensions

- **Batch / Track / Cells**: `21513-b464` / Track C (Mail, IMAP & Messaging Protocols) / `C616-C618`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: M. Crispin and K. Murchison, _Internet Message Access Protocol - SORT and THREAD Extensions_, RFC 5256, Standards Track, June 2008.
  - RFC Editor: <https://www.rfc-editor.org/info/rfc5256>
  - IETF IMAPEXT WG documents: <https://datatracker.ietf.org/wg/imapext/documents/>
  - Protocol summary: <https://smtpedia.com/rfc-5256/>

## 1. Purpose and Capability Advertisement

Base IMAP returns message lists from `SEARCH` in ascending sequence-number or UID order, forcing clients to download envelopes for all matching messages before rendering a sorted mailbox or conversation tree. RFC 5256 defines two server-side extensions that offload sorting and conversation threading to the IMAP server:

- **`SORT`** capability: advertises support for `SORT` and `UID SORT` commands.
- **`THREAD=<algorithm>`** capability: advertises each supported threading algorithm (specifically `THREAD=ORDEREDSUBJECT` and `THREAD=REFERENCES`), and establishes an IANA registry for IMAP threading algorithms.

String collation follows RFC 5255 internationalization rules (at least `I18NLEVEL=1`).

## 2. The SORT and UID SORT Commands

Syntax: `SORT <sort-program> <charset> <search-criteria>` (and `UID SORT` returning UIDs instead of message sequence numbers).

Supported sort criteria keys:

- `ARRIVAL`: internal date and time of the message on the server.
- `CC`: addr-mailbox of the first `Cc` address.
- `DATE`: sent date and time from the RFC 2822 `Date` header (falling back to arrival date if missing/invalid).
- `FROM`: addr-mailbox of the first `From` address.
- `SIZE`: RFC 2822 message size in octets.
- `SUBJECT`: base subject text extracted after stripping reply/forward prefixes and normalizing whitespace.
- `TO`: addr-mailbox of the first `To` address.
- `REVERSE`: prefix modifier that reverses the ordering of the immediately following sort key.

The server returns an untagged `* SORT <num1> <num2> ...` response containing matching sequence numbers (or UIDs) in the requested multi-key sort order.

## 3. The THREAD and UID THREAD Commands

Syntax: `THREAD <threading-algorithm> <charset> <search-criteria>` (and `UID THREAD`).

RFC 5256 registers two standard threading algorithms:

1. **`ORDEREDSUBJECT`**:
   - Groups messages by normalized **base subject** (stripping `Re:`, `Fwd:`, and related prefixes), then orders threads and messages within threads by sent date.
   - Low server compute cost, but vulnerable to false merges when unrelated conversations reuse a generic subject and false splits when participants alter the subject mid-thread.
2. **`REFERENCES`**:
   - Reconstructs parent-child reply trees from `Message-ID`, `References`, and `In-Reply-To` headers, introducing dummy parent nodes when intermediate messages are missing from the mailbox.
   - Accurately preserves reply chains even across subject changes; falls back to base-subject grouping for root nodes that share a subject.

The server returns an untagged `* THREAD ...` response encoding nested parenthesized trees of message numbers or UIDs.

## 4. Specification and Design Takeaways for Spec-Gen

- **Mandatory capability gating**: Major hosted mail providers vary in support (e.g., Dovecot and Cyrus IMAP advertise `SORT` and `THREAD=*`, while Gmail omits them); clients must inspect `CAPABILITY` and degrade cleanly to local sorting or alternative extensions.
- **Deterministic tie-breaking**: Multi-key sort programs and header-fallback rules (such as missing `Date` headers falling back to `INTERNALDATE`) should be specified explicitly so client and server views agree.
- **Base-subject normalization**: Both `SORT (SUBJECT)` and `THREAD ORDEREDSUBJECT` depend on RFC 5256's deterministic base-subject extraction algorithm, which is a prime target for property-based parser tests.

## 5. Verification Checklist (Integrator / Reviewer)

- Verify all primary-source URLs resolve cleanly.
- Confirm sort keys, capability tokens, and `ORDEREDSUBJECT`/`REFERENCES` behavior against RFC 5256.
- Confirm additive-only scope under `doc/20261220231503_research_supplement-rfc5256-imap-sort-and-thread/README.md`.
