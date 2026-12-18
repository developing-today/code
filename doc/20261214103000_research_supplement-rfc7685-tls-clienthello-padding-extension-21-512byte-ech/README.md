# Research Supplement: RFC 7685 -- TLS ClientHello Padding Extension (`padding(21)`)

- **Batch**: `21513-b153` (`code-producer-seat`)
- **Track / Cells**: Track B (`B202`-`B204`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [RFC 7685: A Transport Layer Security (TLS) ClientHello Padding Extension](https://www.rfc-editor.org/info/rfc7685/) ([IETF Datatracker history](https://datatracker.ietf.org/doc/rfc7685/history/)), authored by A. Langley (October 2015, updating RFC 5246), covering wire format (`padding(21)`), the 512-byte middlebox compatibility boundary, covert-channel security considerations, and modern reuse in TLS 1.3 Encrypted ClientHello (ECH).

## 2. Wire Format and the 512-Byte Boundary (`B202`)

- **IANA registration**: RFC 7685 permanently registers extension type `padding(21)` in the TLS `ExtensionType Values` registry.
- **Client-only extension**: A client MAY include `padding(21)` in its `ClientHello` message to increase the `ClientHello` size to a desired byte length; servers do not echo `padding(21)` in `ServerHello`.
- **4-byte minimum overhead**: Because every TLS extension header consumes 4 bytes (2-byte extension type + 2-byte length), adding `padding(21)` cannot add fewer than 4 bytes. When a `ClientHello` record payload is already close to 512 bytes (for example, 509-511 bytes), adding the padding extension expands the record payload beyond 512 bytes.
- **Interoperability motivation**: Historically, certain deployed TLS middleboxes and load balancers failed to process `ClientHello` messages falling in the 256-511 byte range; padding pushes those handshakes to at least 512 bytes to avoid silent connection hangs.

## 3. Covert-Channel Security Considerations (`B203`)

- RFC 7685 explicitly warns in its Security Considerations that the arbitrary-length `extension_data` bytes of `padding(21)` can be abused as a **covert channel** if clients are permitted to transmit non-zero or arbitrary payloads.
- Implementations must fill `padding(21)` with zero bytes (`0x00`) and servers/inspectors validating strict conformance should verify that padding payloads contain only zero bytes rather than opaque data.

## 4. Modern Role in TLS 1.3 Encrypted ClientHello (ECH) (`B204`)

- Beyond legacy middlebox workarounds, TLS 1.3 Encrypted ClientHello (ECH) reuses RFC 7685 padding on `ClientHelloInner` to mask length side channels in encrypted SNI (`server_name`) and ALPN lists.
- By rounding `ClientHelloInner` extension sizes up to configured anonymity-set hints (such as `ECHConfig.maximum_name_length` or 32-byte multiples), RFC 7685 padding prevents passive network observers from fingerprinting target hostnames solely from ciphertext length.

## 5. Actionable Engineering & Lint Takeaways

1. **Always zero-fill `padding(21)` bytes and reject non-zero padding in strict parsers**: Mitigate covert-channel exfiltration via handshake padding.
2. **Account for the 4-byte TLS extension header when computing target padded lengths**: Avoid off-by-four bugs that leave `ClientHello` inside the 256-511 byte legacy failure window or misalign ECH padding buckets.
3. **Never echo `padding(21)` from TLS servers**: Echoing a client-only extension violates TLS extension negotiation rules and breaks strict TLS 1.2/1.3 clients.

## 6. References

- [RFC Editor: RFC 7685 - A Transport Layer Security (TLS) ClientHello Padding Extension](https://www.rfc-editor.org/info/rfc7685/)
- [IETF Datatracker: RFC 7685 History](https://datatracker.ietf.org/doc/rfc7685/history/)
