# Research Supplement: RFC 3516 -- IMAP4 Binary Content Extension

- **Batch / Track / Cells**: `21513-b466` / Track C (Mail, IMAP & Messaging Protocols) / `C619-C621`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: L. Nerenberg, _IMAP4 Binary Content Extension_, RFC 3516, Standards Track, April 2003 (later incorporated into IMAP4rev2 / RFC 9051).
  - RFC Editor: <https://www.rfc-editor.org/info/rfc3516/>
  - Full text mirror: <https://www.hjp.at/doc/rfc/rfc3516.html>
  - IMAP4rev2 reference (RFC 9051): <https://datatracker.ietf.org/doc/html/rfc9051>

## 1. Purpose and Capability Advertisement

Standard IMAP4 transmits MIME body parts with their original Content-Transfer-Encoding (CTE), such as `base64` (~33% wire inflation) or `quoted-printable`, and forbids NUL (`0x00`) octets in standard IMAP literals. RFC 3516 defines the `BINARY` extension so servers can decode CTE server-side before transmission and exchange 8-bit-clean binary payloads (including NUL octets) via a new `<literal8>` wire element (`~{n}\r\n...`).

- **Capability token**: Servers supporting RFC 3516 **MUST** advertise `BINARY` in their `CAPABILITY` response.

## 2. FETCH Command and Response Extensions

RFC 3516 adds three `FETCH` request data items:

1. **`BINARY<section-binary>[<partial>]`**: Requests the specified MIME body section after server-side CTE decoding (removing `base64` / `quoted-printable`); optional `<partial>` requests an octet slice of the **decoded** data. Sets the `\Seen` flag like `BODY[]`.
2. **`BINARY.PEEK<section-binary>[<partial>]`**: Identical to `BINARY`, except it does **not** implicitly set the `\Seen` flag.
3. **`BINARY.SIZE<section-binary>`**: Returns the exact decoded octet length that `FETCH BINARY` will emit. RFC 3516 cautions clients not to issue `BINARY.SIZE` needlessly because servers may have to decode the section on demand to compute it.

`FETCH` response items:

- `BINARY<section-binary>[<<number>>]`: Returns an `<nstring>` or `<literal8>` containing the decoded bytes (with `<literal8>` required when decoded bytes contain NUL octets). If `<number>` is present, it denotes the byte offset within the **decoded** section.
- `BINARY.SIZE<section-binary>`: Returns the decoded byte count, which **MUST** match the exact length returned by `FETCH BINARY`.

## 3. Error Handling (`UNKNOWN-CTE`) and APPEND Extensions

- **`NO [UNKNOWN-CTE]`**: If a server does not know how to decode a section's `Content-Transfer-Encoding`, it **MUST** fail the `FETCH BINARY` or `BINARY.SIZE` request with a `NO` response carrying the `UNKNOWN-CTE` response code (allowing clients to fall back to `FETCH BODY[...]`).
- **`APPEND` with `<literal8>` (Section 4.4)**: Clients may append messages containing NUL octets using `<literal8>`. The server may re-encode the CTE for storage (e.g., to `base64`) provided the transformation is strictly lossless; if the destination mailbox cannot store binary content, the server **MUST** fail with `NO [UNKNOWN-CTE]`.

## 4. Specification and Design Takeaways for Spec-Gen

- **Two-stage server decoding contract**: Server implementations must (1) decode CTE and (2) inspect the decoded domain to select `<nstring>` vs. `<literal8>` (emitting `~{n}` whenever NUL octets are present).
- **Avoid side effects before CTE validation**: On non-`PEEK` `FETCH BINARY`, validate that the CTE is decodable before setting `\Seen` so a `NO [UNKNOWN-CTE]` failure does not mark an unread message as seen.

## 5. Verification Checklist (Integrator / Reviewer)

- Verify all primary-source URLs resolve cleanly.
- Confirm `BINARY`, `BINARY.PEEK`, `BINARY.SIZE`, `<literal8>`, and `UNKNOWN-CTE` semantics against RFC 3516.
- Confirm additive-only scope under `doc/20261221002204_research_supplement-rfc3516-imap-binary-content/README.md`.
