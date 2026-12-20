# Keep archive framing and session compression separate

Decision for the compression slice of
[#27734](https://github.com/developing-today/code/issues/27734), using the
[Zstandard dictionary supplement](../../2026-12-12T03-51-00Z_research_supplement-zstd-dictionary-compression-rfc8878-rfc9842-blobs/README.md).

- **Portable presentation archive:** `id-web::presentation` emits a tar in
  a Zstandard frame of raw blocks for `.tar.zst`. The container is valid
  Zstandard; the writer does not compress the bytes or require a dictionary.
  Measuring the suffix or content type by itself cannot establish size
  savings.
- **Live shell patches:** shell revision 16 negotiates compressed MessagePack
  screen patches on byte-capable transports. The compressed payload uses
  raw DEFLATE; the encoder can fall back when compression is not smaller.
  Neither the archive extension nor the HTTP dictionary proposal changes
  that wire contract.

**Defer adopting a dictionary.** First identify a closed corpus and compare
raw and current applicable compression against a pinned dictionary on the
same bytes. Include dictionary download/cache cost, cold browser startup,
decoder memory and CPU, bytes on the wire, and p95 for both small and large
payloads. Report the case where the client does not have the dictionary, and
make sure historical artifacts can still be read without a network fetch.
Require explicit negotiation for a future transport version, rather than
reusing a flag that already means DEFLATE. Eligibility to cache or reuse
content never follows from compression or from the dictionary.

This is an evidence plan, not a measured ratio, new decoder, or release
proposal.
