# Research Supplement: RFC 6093 -- On the Implementation of the TCP Urgent Mechanism

- **Batch / Track / Cells**: `21513-b439` / Track B / `B583-B585`
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - F. Gont and A. Yourtchenko, "On the Implementation of the TCP Urgent Mechanism", RFC 6093, IETF Proposed Standard, January 2011 (`https://www.rfc-editor.org/info/rfc6093/`, `https://datatracker.ietf.org/doc/rfc6093/history/`)
  - Related specifications: RFC 793, RFC 961, RFC 1122 (Section 4.2.2.4), RFC 9293.

## 1. Historical Ambiguity in the Urgent Pointer

RFC 793 contained two contradictory definitions of the TCP Urgent Pointer (valid when the `URG` control bit is set):

- Section 3.1 described the Urgent Pointer as pointing to the sequence number of the octet _following_ the urgent data (`LAST + 1`).
- Section 3.9 (`SND.UP <- SND.NXT - 1`) described it as pointing to the _last_ octet of urgent data (`LAST`).

RFC 961 and RFC 1122 (Section 4.2.2.4) formally clarified that the Urgent Pointer points to the **last octet** of urgent data (`LAST`), not `LAST + 1`. Nevertheless, BSD-derived stacks historically implemented `LAST + 1`, creating persistent interoperability discrepancies across operating systems and middleboxes.

## 2. Inline Urgent Mode vs. the "Out-of-Band" Misconception

RFC 6093 emphasizes that the TCP urgent mechanism is **not** an out-of-band (OOB) side channel:

- Urgent data travels **in-line** in the normal TCP byte stream. The urgent pointer merely marks a point in the stream; when that point lies ahead of `RCV.NXT`, TCP signals the receiving application to enter "urgent mode", returning to "normal mode" once `RCV.NXT` catches up.
- Because the pointer is a single offset per connection, consecutive urgent indications before the first is consumed overwrite the earlier urgent mark, and data originally received as normal bytes can become urgent data if a later segment advances the urgent pointer.
- RFC 1122 requires TCP stacks to support arbitrary-length urgent data, yet POSIX/BSD Sockets APIs often exposed only a single "out-of-band" byte unless `SO_OOBINLINE` was enabled.

## 3. Guidance for Implementations and Applications

- **New Applications**: RFC 6093 recommends that new applications **SHOULD NOT** employ the TCP urgent mechanism, due to cross-stack pointer ambiguity, middlebox interference/scrubbing, and broken OOB abstractions.
- **TCP Stacks**: Implementations **MUST** continue supporting the urgent mechanism so legacy protocols (such as Telnet and FTP control channels) continue to function.
- **Existing Applications Using Urgent Data**: Applications using the Sockets API **MUST** set `SO_OOBINLINE` so urgent data is delivered inline as specified by IETF standards rather than truncated to a single out-of-band byte.

## 4. Verification & Handoff Notes

- Docs-only additive supplement; `compiled_by_producer: false`.
- Integrator verification: check ASCII cleanliness, confirm primary source URLs resolve, and run repository markdown/doc checks if configured.
