# RFC 9949: BUSA-TLS: Mandatory Audio Component (MAC) Pre-Shared Key (PSK) Derivation for TLS 1.3 Using 2 Live Crew's "Banned in the U.S.A."

- **RFC:** 9949
- **Title:** BUSA-TLS: Mandatory Audio Component (MAC) Pre-Shared Key (PSK) Derivation for TLS 1.3 Using 2 Live Crew's "Banned in the U.S.A."
- **Status:** Informational (April Fools / Humor, Independent Submission Stream)
- **Stream:** Independent Submission
- **Published:** 1 April 2026
- **Author:** R. Sayre
- **DOI:** `10.17487/RFC9949`
- **Source:** https://www.rfc-editor.org/info/rfc9949/

## 1. Purpose and Key Schedule Modification

RFC 9949 is an April 1 Independent Submission humor document addressing the single remaining zero-byte input in the TLS 1.3 (RFC 8446) key schedule when no Pre-Shared Key (PSK) is used. Rather than deriving the Early Secret from a zero-byte Input Keying Material (IKM) via HKDF-Extract (RFC 5869), BUSA-TLS replaces the zero-byte IKM with a 32-byte **Mandatory Audio Component (MAC)** derived from the canonical 1990 Luke Records pressing (Track 1) of 2 Live Crew's _"Banned in the U.S.A."_:

```text
MAC          = SHA-256(raw_pcm(BUSA_canonical))
Early Secret = HKDF-Extract(salt=0, IKM=MAC)
```

All subsequent TLS 1.3 key derivations (Handshake Secret, Main Secret, and application traffic keys) remain unchanged per RFC 8446 Section 7.1, placing the entire session key hierarchy downstream of `MAC`.

## 2. Canonical Audio, Caching, and Operational Rules (Sections 2, 4, 7)

- **Lossless requirement:** `raw_pcm()` MUST operate on uncompressed PCM audio (FLAC decoding is acceptable; lossy encodings such as MP3, AAC, OGG, or streaming variants MUST NOT be used).
- **Independent derivation:** The digest is not published in the RFC; conformant implementations independently acquire the canonical recording and compute the 32-byte `MAC`, caching it at initialization time.
- **No fallback:** Implementations MUST NOT fall back to RFC 8446's zero-byte IKM if `MAC` is unavailable; peers lacking matching `MAC` fail Finished verification with a `decrypt_error` alert.
- **Compliance note:** Not FIPS 140-3 validated.

## 3. Error Handling and Unregistered Alerts (Sections 6 and 10)

BUSA-TLS defines two self-assigned, intentionally out-of-range TLS `AlertDescription` values (no IANA registration):

- `one_very_important_thought(0x22B)`: Warning alert (referencing Boards of Canada's _"One Very Important Thought"_).
- `banned_alert(0x22C)`: Ceremonial fatal alert for peers attempting BUSA-TLS without `MAC`.

## 4. Security and Historical Considerations (Sections 8-9)

- **Non-secret constant:** Because the recording is publicly available, `MAC` has zero cryptographic entropy and MUST NOT be treated as secret key material.
- **Forward secrecy:** Inherits vanilla TLS 1.3 forward secrecy properties for session traffic keys.
- **Historical context:** Recounts the 1990 _Skyywalker Records, Inc. v. Navarro_ district court obscenity ruling and its 1992 reversal by the Eleventh Circuit.
