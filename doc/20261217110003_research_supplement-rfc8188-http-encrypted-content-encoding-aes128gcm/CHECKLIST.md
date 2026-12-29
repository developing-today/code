# RFC 8188 aes128gcm Validation Checklist

Follow-up to issue #27239, beside the RFC 8188 research supplement
in this directory. Normative checklist for any `aes128gcm` sender or
receiver in this repo, plus an audit of the two existing senders.
It changes no behaviour by itself.

## 1. Header parsing (receiver)

The encryption header is: 16-octet salt, 4-octet big-endian record
size `rs`, 1-octet `idlen`, then `idlen` octets of `keyid`.

- C1. Reject a body shorter than 21 octets, or shorter than
  21 + `idlen`, before any key derivation. Truncated headers are
  malformed input, not a decryption failure to retry.
- C2. Reject `rs < 18`. The minimum record is 1 octet of padding
  delimiter plus the 16-octet AEAD tag, so a smaller `rs` cannot
  encode even an empty final record; RFC 8188 declares it invalid.
  Also reject an `rs` so large it defeats the receiver's memory
  bound: cap accepted `rs` at a configured maximum (the senders
  here use 4096) instead of allocating on the sender's say-so.
- C3. `keyid` is an opaque key selector. An unknown `keyid` is a
  clean rejection; never fall back to "try every key we hold",
  which turns the receiver into a key-guessing oracle and hides
  misconfiguration.
- C4. Exactly one `aes128gcm` value in Content-Encoding, and no
  other content coding combined with it (Section 4).

## 2. Record and delimiter validation (receiver)

- C5. Records are `rs` octets each except the last, which may be
  shorter but never empty and never longer than `rs`. A body whose
  length implies a zero-length final record is truncated or padded
  garbage: reject.
- C6. Every non-final record's plaintext ends with delimiter octet
  0x01 followed only by zero padding; the final record ends with
  0x02 followed only by zero padding. Any other delimiter, or
  non-zero padding after the delimiter, is a hard rejection of the
  whole message. This is the truncation check: a message cut short
  presents a 0x01 record as its last, and must fail here rather
  than decrypt to a plausible prefix.
- C7. AEAD tag failure on any record rejects the whole message.
  Never release plaintext from earlier records of a message whose
  later record fails: streaming receivers buffer or spool until
  the final record validates, or document exactly why partial
  release is safe for their consumer.
- C8. Nonce sequence numbers increment per record from the derived
  nonce base; a receiver must not accept a record count that would
  wrap the sequence into nonce reuse under one content key.

## 3. Sender requirements

- C9. Fresh random 16-octet salt per message, from the platform
  CSPRNG. Salt reuse under one keying material reuses the content
  key and nonce base; there is no "deterministic salt" exception.
- C10. `rs` is chosen deliberately (4096 here) and the plaintext is
  actually framed at that size: a single-record sender must bound
  its plaintext so the one record, delimiter and tag included,
  does not exceed `rs`. Advertising `rs=4096` while emitting a
  larger single record is a spec violation receivers may reject
  under C5.
- C11. The final record carries delimiter 0x02 even when the
  plaintext exactly fills a record boundary; an extra empty final
  record is how that case is encoded, never a missing delimiter.
- C12. Padding, when used to hide length, is distributed across
  records rather than concentrated at the tail, and padding length
  is not a function of secret content.

## 4. Compression prohibition

- C13. `aes128gcm` is never combined with a compression content
  coding (gzip, br, deflate) in either direction, and senders do
  not compress-then-encrypt application payloads that mix
  attacker-controlled input with secrets. Compression length is a
  side channel against the encrypted content (the CRIME/BREACH
  family); RFC 8291 makes the single-coding rule a MUST for Web
  Push, and this repo applies it to every aes128gcm use.
- C14. A receiver seeing `Content-Encoding: gzip, aes128gcm` (or
  any multi-coding list containing aes128gcm) rejects under C4
  rather than decoding in order.

## 5. Audit: existing senders (2026-12-24)

Two senders exist, same construction: `pm-stack/console/src/push.ts`
and `pm-stack/notify-relay/src/push.ts` (RFC 8291 Web Push). No
receiver exists in the repo; Sections 1-2 bind any future one.

- C9 held: `crypto.getRandomValues(new Uint8Array(16))` per message
  in both copies; CEK and nonce derived by HKDF from that salt.
- C11/C6 sender side held: single record, plaintext concatenated
  with delimiter octet 2, AES-GCM sealed.
- C4/C13 held: `Content-Encoding` is exactly `aes128gcm`, body is
  `application/octet-stream`, no compression anywhere in the path.
- C2 sender side held: `rs` is written as 4096, well above 18.
- C10 gap, recorded not fixed here: neither copy bounds the
  plaintext length before sealing, so a body larger than
  4096 - 1 (delimiter) - 16 (tag) octets would emit one record
  larger than the advertised `rs`. In practice push services cap
  payloads near 4 KB and would reject first, but the sender-side
  bound belongs in `encryptPayload` so the violation is impossible
  rather than externally prevented. Filed as the follow-up noted
  on issue #27239; this checklist is the acceptance reference.

Refs #27239
Refs #21513
Refs #18437
Refs #20785
